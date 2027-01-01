//! Takes a test item through the shop on a temporary copy of the real services:
//! sold, reviewed, installed, updated and withdrawn, with a restart between.
//!
//! The store's SQL is applied to the copy first, as a deploy would. Then the
//! check runs on `enedi_platform_host`, and on the deployed function's own code
//! when its folder is given.
//!
//! `tools/check-shop.sh` makes the copy, runs this and deletes the copy. This
//! writes accounts and listings, so it stops before the first write when any
//! address is the live store's.

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Cursor, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitCode, Stdio};
use std::time::{Duration, Instant};

use enedi_core::library::sha256_hex;
use enedi_core::platform::social::unix_iso;
use enedi_core::platform::{connect_database, hex_encode};
use serde_json::{json, Value};

/// The live store's database endpoint and branch.
const LIVE: [&str; 2] = ["ep-orange-violet-bgpbc8fe", "br-falling-salad-bge6drs1"];
/// Neon Auth checks the Origin header, and trusts localhost origins.
const ORIGIN: &str = "http://localhost";
const SESSION_COOKIE: &str = "__Secure-neon-auth.session_token";

const STORE_SQL: &str = include_str!("../../../platform/accounts_store.sql");

type Outcome<T = ()> = Result<T, String>;

fn main() -> ExitCode {
    let Some(file) = std::env::args().nth(1) else {
        eprintln!("Run tools/check-shop.sh. It makes the copy of the store that this needs.");
        return ExitCode::FAILURE;
    };
    let second = std::env::args().nth(2);
    if let Some(answer) = for_the_script(&file, second.as_deref()) {
        return match answer {
            Ok(words) => {
                println!("{words}");
                ExitCode::SUCCESS
            }
            Err(message) => {
                eprintln!("{message}");
                ExitCode::FAILURE
            }
        };
    }
    let functions = second.map(PathBuf::from);
    match read_keys(Path::new(&file)).and_then(|keys| check(&keys, functions)) {
        Ok(()) => {
            println!("\nThe shop works on the copy of the real services.");
            ExitCode::SUCCESS
        }
        Err(message) => {
            eprintln!("\nStopped: {message}");
            ExitCode::FAILURE
        }
    }
}

/// What `tools/check-shop.sh` asks while it makes the copy. It passes on what
/// Neon said, and None means that this is no such question.
fn for_the_script(question: &str, name: Option<&str>) -> Option<Outcome<String>> {
    match question {
        "in-two-hours" => {
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("a clock after 1970");
            Some(Ok(unix_iso(now.as_secs() as i64 + 2 * 60 * 60)))
        }
        "branch-id" | "owner-of" => {
            let mut said = String::new();
            let read = std::io::stdin().read_to_string(&mut said);
            Some(
                read.map_err(|err| err.to_string())
                    .and_then(|_| picked(&said, name)),
            )
        }
        _ => None,
    }
}

/// The new branch's id, or the owner of the database with this name.
fn picked(said: &str, database: Option<&str>) -> Outcome<String> {
    let said: Value =
        serde_json::from_str(said).map_err(|_| "Neon's answer was not JSON.".to_string())?;
    let found = match database {
        None => &said["branch"]["id"],
        Some(name) => said
            .as_array()
            .into_iter()
            .flatten()
            .find(|row| row["name"] == name)
            .map_or(&Value::Null, |row| &row["owner_name"]),
    };
    found
        .as_str()
        .map(str::to_string)
        .ok_or_else(|| match database {
            None => "Neon made a copy and did not give its id.".into(),
            Some(name) => format!("The copy has no database named {name}."),
        })
}

type Keys = BTreeMap<String, String>;

fn read_keys(path: &Path) -> Outcome<Keys> {
    let text = std::fs::read_to_string(path)
        .map_err(|err| format!("the file of keys did not open: {err}"))?;
    Ok(parse_keys(&text))
}

fn parse_keys(text: &str) -> Keys {
    text.lines()
        .filter_map(|line| {
            let line = line.trim();
            let (name, value) = line
                .strip_prefix("export ")
                .unwrap_or(line)
                .split_once('=')?;
            let value = value.trim();
            let bare = ['"', '\'']
                .into_iter()
                .find_map(|quote| value.strip_prefix(quote)?.strip_suffix(quote))
                .unwrap_or(value);
            (!name.starts_with('#')).then(|| (name.trim().to_string(), bare.to_string()))
        })
        .collect()
}

fn key<'a>(keys: &'a Keys, name: &str) -> Outcome<&'a str> {
    keys.get(name)
        .map(String::as_str)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| format!("{name} is missing from the copy's settings."))
}

/// Refuse the live store. Nothing is written before this passes.
fn refuse_live(keys: &Keys) -> Outcome {
    let copy = key(keys, "NEON_BRANCH_ID")?;
    for name in ["DATABASE_URL", "NEON_AUTH_BASE_URL", "AWS_ENDPOINT_URL_S3"] {
        let address = key(keys, name)?;
        if LIVE.iter().any(|live| address.contains(live)) {
            return Err(format!(
                "{name} is the live store's. This check only runs on a copy."
            ));
        }
    }
    if LIVE.contains(&copy) {
        return Err("NEON_BRANCH_ID is the live store's. This check only runs on a copy.".into());
    }
    let storage = key(keys, "AWS_ENDPOINT_URL_S3")?;
    if !storage.contains(copy) && !on_this_machine(storage) {
        return Err("The package storage belongs to another branch than the database copy.".into());
    }
    Ok(())
}

fn on_this_machine(url: &str) -> bool {
    url.starts_with("http://127.0.0.1:")
}

/// The database says which branch it is, whatever its address says.
fn refuse_live_database(client: &mut postgres::Client, copy: &str) -> Outcome {
    let row = client
        .query_one("select current_setting('neon.branch_id', true)", &[])
        .map_err(said)?;
    let branch: Option<String> = row.get(0);
    match branch.filter(|name| !name.is_empty()) {
        Some(branch) if branch != copy => {
            Err("The database is another branch than the copy. Nothing was written.".into())
        }
        _ => Ok(()),
    }
}

/// Everything `accounts_store.sql` builds on that this database lacks, all at
/// once, so one run of the check names the whole list.
fn missing(db: &mut postgres::Client) -> Outcome<Vec<String>> {
    db.query(
        "select 'table ' || name from unnest(array['public.news_posts', 'public.shop_releases',
             'public.featured_scenarios', 'public.social_accounts', 'public.social_posts',
             'public.platform_secrets', 'neon_auth.user', 'neon_auth.session']) name
           where to_regclass(name) is null
         union all
         select 'function ' || name from unnest(array['public.touch_updated_at()',
             'auth.user_id()']) name
           where to_regprocedure(name) is null
         union all
         select 'role ' || name from unnest(array['anonymous', 'authenticated', 'socialsync',
             'shopsvc']) name
           where not exists (select 1 from pg_roles where rolname = name)",
        &[],
    )
    .map(|rows| rows.iter().map(|row| row.get(0)).collect())
    .map_err(said)
}

fn said(err: postgres::Error) -> String {
    err.as_db_error()
        .map(|db| format!("the database said: {}", db.message()))
        .unwrap_or_else(|| "the database connection failed".into())
}

fn step(words: &str) {
    println!("  ok  {words}");
}

fn ensure(holds: bool, otherwise: impl FnOnce() -> String) -> Outcome {
    if holds {
        Ok(())
    } else {
        Err(otherwise())
    }
}

fn check(keys: &Keys, functions: Option<PathBuf>) -> Outcome {
    refuse_live(keys)?;
    let copy = key(keys, "NEON_BRANCH_ID")?;
    let mut db = connect_database(key(keys, "DATABASE_URL")?)?;
    refuse_live_database(&mut db, copy)?;
    println!("Checking the shop on the copy {copy}\n");
    let before = listings(&mut db)?;
    step(&format!(
        "opened the copy, which holds {} submissions",
        before.len()
    ));

    let absent = missing(&mut db)?;
    ensure(absent.is_empty(), || {
        format!(
            "The store's SQL needs these, and the copy does not have them: {}.",
            absent.join(", ")
        )
    })?;
    db.batch_execute(STORE_SQL).map_err(said)?;
    step("applied the store's SQL to the copy");

    let run = random_hex(4)?;
    let auth = key(keys, "NEON_AUTH_BASE_URL")?;
    let mut account = |name: &str, admin: bool| Account::create(&mut db, auth, name, &run, admin);
    let seller = account("seller", false)?;
    let reviewer = account("reviewer", true)?;
    let buyer = account("buyer", false)?;
    step("made a seller, a reviewer and a buyer, and signed each in");

    let people = People {
        seller,
        reviewer,
        buyer,
    };

    let mut programs = vec![Program::Host];
    programs.extend(functions.map(Program::Function));
    for program in &programs {
        println!("\n{}", program.name());
        let work = tempdir(&random_hex(4)?)?;
        trade(program, keys, &mut db, &people, &work.0)?;
    }
    println!();

    let after = listings(&mut db)?;
    for (id, held) in &before {
        ensure(after.get(id) == Some(held), || {
            format!("Submission {id}, which was there before, was changed or lost.")
        })?;
    }
    ensure(after.len() == before.len() + 2 * programs.len(), || {
        format!(
            "Expected {} new submissions, and found {} where there were {}.",
            2 * programs.len(),
            after.len(),
            before.len()
        )
    })?;
    step("every submission that was there before is unchanged");
    Ok(())
}

struct People {
    seller: Account,
    reviewer: Account,
    buyer: Account,
}

/// One item sold, reviewed, installed, replaced and withdrawn on `program`.
fn trade(
    program: &Program,
    keys: &Keys,
    db: &mut postgres::Client,
    people: &People,
    work: &Path,
) -> Outcome {
    let People {
        seller,
        reviewer,
        buyer,
    } = people;
    let secret = random_hex(32)?;
    let mut host = Shop::start(program, keys, &secret, &work.join("first.json"))?;
    let item = format!("shop-check-{}", random_hex(4)?);
    let first = package(&item, "first")?;
    let v1 = sell(&host, seller, &item, &first)?;
    step("sent version 1 for review, with its package uploaded");
    refused(&host, buyer, "/download", json!({"id": v1}), 404)?;
    refused(
        &host,
        seller,
        "/admin/review",
        json!({"id": v1, "action": "approve"}),
        403,
    )?;
    step("a buyer cannot fetch it yet, and the seller cannot approve it");

    // The second host starts with an empty folder, so all it knows is what the
    // first one saved in the database and the bucket.
    drop(host);
    host = Shop::start(program, keys, &secret, &work.join("second.json"))?;
    approve(&host, reviewer, &v1)?;
    ensure(status_of(db, &v1)? == "approved", || {
        "The approval did not reach the database.".into()
    })?;
    let listed = db
        .query_opt(
            "select price_minor, price_currency from public.shop_listings where id::text = $1",
            &[&v1],
        )
        .map_err(said)?
        .map(|row| (row.get::<_, i32>(0), row.get::<_, String>(1)));
    ensure(listed == Some((450, "GBP".into())), || {
        format!("The listing shows {listed:?} as the planned price, not 450 pence.")
    })?;
    step("restarted the shop, and the reviewer approved version 1 with its planned price");
    fetch(&host, buyer, keys, &v1, &first)?;
    install(&host, buyer, &item, &v1, 1)?;
    step("the buyer downloaded version 1 from the bucket unchanged, and installed it");

    let second = package(&item, "second")?;
    let v2 = sell(&host, seller, &item, &second)?;
    approve(&host, reviewer, &v2)?;
    fetch(&host, buyer, keys, &v2, &second)?;
    install(&host, buyer, &item, &v2, 2)?;
    ensure(status_of(db, &v1)? == "superseded", || {
        "Version 2 did not replace version 1 in the Shop.".into()
    })?;
    fetch(&host, buyer, keys, &v1, &first)?;
    step("version 2 replaced it, and the buyer can still fetch version 1");

    call(&host, seller, "/submit/withdraw", json!({"id": v2}))?;
    refused(&host, buyer, "/download", json!({"id": v2}), 404)?;
    ensure(status_of(db, &v2)? == "withdrawn", || {
        "The withdrawal did not reach the database.".into()
    })?;
    step("the seller withdrew it, and it left the Shop");
    Ok(())
}

/// Each submission's words and state, to see that others are left alone.
fn listings(db: &mut postgres::Client) -> Outcome<BTreeMap<String, String>> {
    let rows = db
        .query(
            "select id::text, concat_ws('|', owner_id, kind, item_id, title, version, status,
                package_key, package_sha256, cover_key, review_note, reviewed_by,
                reviewed_at, approved_at, submitted_at, created_at)
             from public.shop_submissions",
            &[],
        )
        .map_err(said)?;
    Ok(rows.iter().map(|row| (row.get(0), row.get(1))).collect())
}

fn status_of(db: &mut postgres::Client, id: &str) -> Outcome<String> {
    db.query_opt(
        "select status from public.shop_submissions where id::text = $1",
        &[&id],
    )
    .map_err(said)?
    .map(|row| row.get(0))
    .ok_or_else(|| format!("Submission {id} is not in the database."))
}

struct Account {
    name: String,
    auth: String,
    cookie: String,
}

impl Account {
    /// example.com takes no mail, so the code that sign-up sends reaches nobody.
    fn create(
        db: &mut postgres::Client,
        auth: &str,
        name: &str,
        run: &str,
        admin: bool,
    ) -> Outcome<Self> {
        let auth = auth.trim_end_matches('/').to_string();
        let email = format!("shop-check-{name}-{run}@example.com");
        let password = random_hex(16)?;
        let sign_up =
            json!({"name": format!("Shop check {name}"), "email": email, "password": password});
        // A new copy's sign-in service can take a moment to answer.
        let late = Instant::now() + Duration::from_secs(90);
        loop {
            let reply = post(
                &format!("{auth}/sign-up/email"),
                &sign_up,
                &[("Origin", ORIGIN)],
            )?;
            if reply.ok() {
                break;
            }
            if reply.status < 500 && reply.status != 404 || Instant::now() > late {
                return Err(format!(
                    "The copy made no {name} account: {}",
                    reply.words()
                ));
            }
            std::thread::sleep(Duration::from_secs(3));
        }
        let role = if admin { "admin" } else { "user" };
        let changed = db
            .execute(
                "update neon_auth.\"user\" set \"emailVerified\" = true, role = $2 where email = $1",
                &[&email, &role],
            )
            .map_err(said)?;
        ensure(changed == 1, || {
            "The copy's sign-in service does not write to the copy's database.".into()
        })?;
        let reply = post(
            &format!("{auth}/sign-in/email"),
            &json!({"email": email, "password": password}),
            &[("Origin", ORIGIN)],
        )?;
        let cookie = reply
            .cookies
            .iter()
            .filter_map(|line| line.split(';').next())
            .find(|pair| pair.starts_with(SESSION_COOKIE))
            .ok_or_else(|| format!("The {name} could not sign in: {}", reply.words()))?
            .to_string();
        Ok(Self {
            name: name.to_string(),
            auth,
            cookie,
        })
    }

    fn token(&self) -> Outcome<String> {
        let reply = finish(
            ureq::get(&format!("{}/get-session", self.auth))
                .set("Origin", ORIGIN)
                .set("Cookie", &self.cookie)
                .call(),
        )?;
        reply
            .token
            .clone()
            .ok_or_else(|| format!("The {} got no token: {}", self.name, reply.words()))
    }
}

struct Reply {
    status: u16,
    body: Vec<u8>,
    cookies: Vec<String>,
    token: Option<String>,
}

impl Reply {
    fn ok(&self) -> bool {
        self.status < 300
    }

    fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap_or(Value::Null)
    }

    /// What the service said, without anything it signed.
    fn words(&self) -> String {
        let body = self.json();
        let text = ["error", "message", "code"]
            .into_iter()
            .find_map(|name| body[name].as_str())
            .unwrap_or("no reason given");
        format!("{} {text}", self.status)
    }
}

fn finish(sent: Result<ureq::Response, ureq::Error>) -> Outcome<Reply> {
    let response = match sent {
        Ok(response) | Err(ureq::Error::Status(_, response)) => response,
        // The kind only: the whole error repeats the address, which can be signed.
        Err(ureq::Error::Transport(fault)) => {
            return Err(format!("a service did not answer: {}", fault.kind()))
        }
    };
    let status = response.status();
    let cookies = response
        .all("set-cookie")
        .into_iter()
        .map(str::to_string)
        .collect();
    let token = response.header("set-auth-jwt").map(str::to_string);
    let mut body = Vec::new();
    response
        .into_reader()
        .take(8 * 1024 * 1024)
        .read_to_end(&mut body)
        .map_err(|err| format!("a reply was cut off: {}", err.kind()))?;
    Ok(Reply {
        status,
        body,
        cookies,
        token,
    })
}

fn post(url: &str, body: &Value, headers: &[(&str, &str)]) -> Outcome<Reply> {
    let mut request = ureq::post(url)
        .timeout(Duration::from_secs(60))
        .set("Content-Type", "application/json");
    for (name, value) in headers {
        request = request.set(name, value);
    }
    finish(request.send_string(&body.to_string()))
}

/// The two programs that can serve the shop.
enum Program {
    Host,
    /// The folder of the function that Neon runs.
    Function(PathBuf),
}

impl Program {
    fn name(&self) -> &'static str {
        match self {
            Self::Host => "The Rust shop host",
            Self::Function(_) => "The function that Neon runs",
        }
    }

    fn command(&self) -> Outcome<Command> {
        match self {
            Self::Host => {
                let program = std::env::current_exe()
                    .map_err(|err| err.to_string())?
                    .with_file_name(format!(
                        "enedi_platform_host{}",
                        std::env::consts::EXE_SUFFIX
                    ));
                let mut command = Command::new(program);
                command.args(["--port", "0"]);
                Ok(command)
            }
            Self::Function(folder) => {
                let mut command = Command::new("node");
                command.arg(folder.with_file_name("serve.mjs")).arg("shop");
                Ok(command)
            }
        }
    }
}

/// One running shop.
struct Shop {
    child: Child,
    url: String,
}

impl Shop {
    fn start(program: &Program, keys: &Keys, secret: &str, state: &Path) -> Outcome<Self> {
        let mut command = program.command()?;
        // Channel tokens stay out: some change when used, and the live store needs them.
        for name in [
            "X_BEARER_TOKEN",
            "DISCORD_BOT_TOKEN",
            "INSTAGRAM_TOKEN",
            "TIKTOK_CLIENT_KEY",
            "TIKTOK_CLIENT_SECRET",
            "TIKTOK_REFRESH_TOKEN",
            "NEON_AUTH_JWKS_URL",
            "AWS_S3_BUCKET",
            "SHOP_AI_KEY",
            "NEON_AI_GATEWAY_BASE_URL",
            "NEON_AI_GATEWAY_TOKEN",
        ] {
            command.env_remove(name);
        }
        for name in [
            "DATABASE_URL",
            "NEON_AUTH_BASE_URL",
            "AWS_ACCESS_KEY_ID",
            "AWS_SECRET_ACCESS_KEY",
            "AWS_ENDPOINT_URL_S3",
            "AWS_REGION",
        ] {
            command.env(name, key(keys, name)?);
        }
        let mut child = command
            .env("SHOP_BUCKET", bucket(keys))
            .env("DM_PLATFORM_LIVE", "1")
            .env("DM_PLATFORM_SIGNING_SECRET", secret)
            .env("DM_PLATFORM_STATE", state)
            .stdout(Stdio::piped())
            .spawn()
            .map_err(|err| format!("the shop's program did not start: {err}"))?;
        let mut lines = BufReader::new(child.stdout.take().expect("piped above")).lines();
        let url = lines.by_ref().map_while(Result::ok).find_map(|line| {
            let link = line.trim().strip_prefix("http://127.0.0.1:")?.to_string();
            let port: String = link.chars().take_while(char::is_ascii_digit).collect();
            Some(format!("http://127.0.0.1:{port}"))
        });
        // Keep reading, so the program never writes to a closed pipe.
        std::thread::spawn(move || lines.map_while(Result::ok).for_each(drop));
        let shop = Self {
            child,
            url: url.unwrap_or_default(),
        };
        ensure(!shop.url.is_empty(), || {
            "The shop's program gave no address.".into()
        })?;
        Ok(shop)
    }
}

impl Drop for Shop {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn bucket(keys: &Keys) -> &str {
    key(keys, "SHOP_BUCKET").unwrap_or("shop-packages")
}

fn ask(shop: &Shop, who: &Account, route: &str, body: &Value) -> Outcome<Reply> {
    let bearer = format!("Bearer {}", who.token()?);
    post(
        &format!("{}{route}", shop.url),
        body,
        &[("Authorization", &bearer)],
    )
}

fn call(shop: &Shop, who: &Account, route: &str, body: Value) -> Outcome<Value> {
    let reply = ask(shop, who, route, &body)?;
    ensure(reply.ok(), || {
        format!("{route} refused the {}: {}", who.name, reply.words())
    })?;
    Ok(reply.json())
}

fn refused(shop: &Shop, who: &Account, route: &str, body: Value, status: u16) -> Outcome {
    let reply = ask(shop, who, route, &body)?;
    ensure(reply.status == status, || {
        format!(
            "{route} should have refused the {} with {status}, and answered {}",
            who.name,
            reply.words()
        )
    })
}

fn sell(shop: &Shop, seller: &Account, item: &str, package: &[u8]) -> Outcome<String> {
    let started = call(
        shop,
        seller,
        "/submit/start",
        json!({
            "kind": "scenario",
            "item_id": item,
            "title": "Shop check",
            "summary": "Made by the shop check on a copy of the store.",
            "price_minor": 450,
            "price_currency": "GBP",
            "declarations": {"owns_rights": true, "ai_use": "none", "credits_sources": true, "accepts_terms": true},
            "package": {"bytes": package.len(), "sha256": sha256_hex(package)},
        }),
    )?;
    ensure(
        started["price_minor"] == 450 && started["price_currency"] == "GBP",
        || "The shop did not keep the planned price.".into(),
    )?;
    let id = started["id"].as_str().unwrap_or("").to_string();
    let upload = started["upload_url"].as_str().unwrap_or("");
    let reply = finish(
        ureq::put(upload)
            .set("Content-Type", "application/zip")
            .send_bytes(package),
    )?;
    ensure(reply.ok(), || {
        format!("The package upload was refused: {}", reply.words())
    })?;
    let sent = call(shop, seller, "/submit/finish", json!({"id": id}))?;
    ensure(sent["status"] == "pending", || {
        "The submission did not go to review.".into()
    })?;
    Ok(id)
}

fn approve(shop: &Shop, reviewer: &Account, id: &str) -> Outcome {
    call(
        shop,
        reviewer,
        "/admin/review",
        json!({"id": id, "action": "approve"}),
    )
    .map(|_| ())
}

/// The link must lead to the bucket itself, and to the very bytes the seller sent.
fn fetch(shop: &Shop, buyer: &Account, keys: &Keys, id: &str, package: &[u8]) -> Outcome {
    let info = call(shop, buyer, "/download", json!({"id": id}))?;
    let url = info["url"].as_str().unwrap_or("");
    let storage = format!(
        "{}/{}/",
        key(keys, "AWS_ENDPOINT_URL_S3")?.trim_end_matches('/'),
        bucket(keys)
    );
    ensure(url.starts_with(&storage), || {
        "The download did not come from the bucket. Its package may not have been stored there."
            .into()
    })?;
    let reply = finish(ureq::get(url).timeout(Duration::from_secs(60)).call())?;
    ensure(reply.ok(), || {
        format!("The bucket refused the signed link with {}.", reply.status)
    })?;
    ensure(reply.body == package, || {
        "The bucket returned other bytes than the seller sent.".into()
    })
}

fn install(shop: &Shop, buyer: &Account, item: &str, id: &str, version: i64) -> Outcome {
    let info = call(
        shop,
        buyer,
        "/install",
        json!({"id": id, "listing_key": item}),
    )?;
    ensure(info["version"] == version, || {
        format!(
            "Installed version {} instead of {version}.",
            info["version"]
        )
    })
}

fn package(item: &str, edition: &str) -> Outcome<Vec<u8>> {
    let scenario = format!(
        "id: {item}\ntitle: Shop check\nstarting_location: quay\nlocations:\n- id: quay\n  name: The quay\n  description: The {edition} edition.\n"
    );
    let manifest = json!({"kind": "scenario", "item_id": item, "main": "scenario.yaml"});
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default();
    for (name, text) in [
        ("enedi.json", manifest.to_string()),
        ("scenario.yaml", scenario),
    ] {
        zip.start_file(name, options)
            .map_err(|err| err.to_string())?;
        zip.write_all(text.as_bytes())
            .map_err(|err| err.to_string())?;
    }
    zip.finish()
        .map(Cursor::into_inner)
        .map_err(|err| err.to_string())
}

fn random_hex(bytes: usize) -> Outcome<String> {
    let mut drawn = vec![0u8; bytes];
    getrandom::getrandom(&mut drawn).map_err(|err| err.to_string())?;
    Ok(hex_encode(&drawn))
}

struct Work(PathBuf);

impl Drop for Work {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn tempdir(run: &str) -> Outcome<Work> {
    let path = std::env::temp_dir().join(format!("enedi-check-shop-{run}"));
    std::fs::create_dir_all(&path).map_err(|err| err.to_string())?;
    Ok(Work(path))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_script_gets_the_copys_id_and_its_databases_owner() {
        let made = r#"{"branch": {"id": "br-copy-1", "name": "shop-check"}}"#;
        assert_eq!(picked(made, None).unwrap(), "br-copy-1");
        assert!(picked("{}", None)
            .unwrap_err()
            .contains("did not give its id"));
        assert!(picked("npm notice", None).unwrap_err().contains("not JSON"));
        let listed =
            r#"[{"name": "other", "owner_name": "them"}, {"name": "enedi", "owner_name": "us"}]"#;
        assert_eq!(picked(listed, Some("enedi")).unwrap(), "us");
        assert!(picked(listed, Some("gone"))
            .unwrap_err()
            .contains("named gone"));
        let expires = for_the_script("in-two-hours", None).unwrap().unwrap();
        assert!(expires.ends_with('Z') && expires.contains('T'), "{expires}");
        assert!(for_the_script("/tmp/keys.env", None).is_none());
    }

    fn copy() -> Keys {
        parse_keys(
            "# a comment\nNEON_BRANCH_ID=br-copy-1\nexport DATABASE_URL=\"postgresql://o:p=1@ep-copy-1.c-9.neon.tech/enedi\"\n\
             NEON_AUTH_BASE_URL='https://ep-copy-1.neonauth.c-9.neon.tech/enedi/auth'\n\
             AWS_ENDPOINT_URL_S3=https://br-copy-1.storage.c-9.neon.tech\n",
        )
    }

    #[test]
    fn a_copy_is_checked_and_every_live_address_is_refused() {
        assert_eq!(refuse_live(&copy()), Ok(()));
        for (name, value) in [
            (
                "DATABASE_URL",
                "postgresql://o:p@ep-orange-violet-bgpbc8fe-pooler.c-9.neon.tech/enedi",
            ),
            (
                "NEON_AUTH_BASE_URL",
                "https://ep-orange-violet-bgpbc8fe.neonauth.c-9.neon.tech/enedi/auth",
            ),
            (
                "AWS_ENDPOINT_URL_S3",
                "https://br-falling-salad-bge6drs1.storage.c-9.neon.tech",
            ),
            (
                "AWS_ENDPOINT_URL_S3",
                "https://br-other-2.storage.c-9.neon.tech",
            ),
            ("NEON_BRANCH_ID", "br-falling-salad-bge6drs1"),
            ("DATABASE_URL", ""),
        ] {
            let mut keys = copy();
            keys.insert(name.into(), value.into());
            assert!(refuse_live(&keys).is_err(), "{name}={value}");
        }
    }

    #[test]
    fn quoted_values_keep_their_equals_signs() {
        assert_eq!(
            copy()["DATABASE_URL"],
            "postgresql://o:p=1@ep-copy-1.c-9.neon.tech/enedi"
        );
    }
}
