//! The shop check against stand-ins for the sign-in service and the bucket, and
//! a local Postgres that holds the store's own schema.

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::process::{Command, Output};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use enedi_core::platform::connect_database;
use serde_json::{json, Value};

/// Never `DATABASE_URL`: this makes and drops databases and roles.
fn local() -> String {
    std::env::var("ENEDI_TEST_POSTGRES").unwrap_or_else(|_| {
        "postgresql://ubuntu@/postgres?host=/var/run/postgresql&sslmode=disable".into()
    })
}

const ACCOUNTS: &str = include_str!("accounts.sql");

#[derive(Clone, Copy, PartialEq)]
enum Bucket {
    Works,
    RefusesUploads,
    ChangesPackages,
}

struct Copy {
    database: String,
    url: String,
    services: String,
}

impl Copy {
    /// None where no Postgres listens on the local socket.
    fn make(name: &str, bucket: Bucket) -> Option<Self> {
        // Roles belong to the whole server, so two copies cannot be made at once.
        static MAKING: Mutex<()> = Mutex::new(());
        let _making = MAKING.lock().unwrap_or_else(|err| err.into_inner());
        let mut server = match connect_database(&local()) {
            Ok(server) => server,
            Err(err) if std::env::var_os("ENEDI_REQUIRE_POSTGRES").is_some() => {
                panic!("these tests must have a Postgres: {err}")
            }
            Err(_) => return None,
        };
        let database = format!("enedi_check_shop_{name}_{}", std::process::id());
        server
            .batch_execute(&format!("create database {database}"))
            .unwrap();
        let url = local().replace("/postgres?", &format!("/{database}?"));
        let mut db = connect_database(&url).unwrap();
        db.batch_execute(ACCOUNTS).unwrap();
        for schema in ["schema.sql", "accounts_store.sql"] {
            let path = format!("{}/../platform/{schema}", env!("CARGO_MANIFEST_DIR"));
            db.batch_execute(&std::fs::read_to_string(path).unwrap())
                .unwrap_or_else(|err| panic!("{schema}: {err:?}"));
        }
        // The live store dropped this table when roles replaced it.
        db.batch_execute("drop table public.platform_admins cascade")
            .unwrap();
        db.batch_execute(
            "insert into public.shop_submissions (owner_id, kind, item_id, title, status)
             values ('someone', 'scenario', 'theirs', 'Someone''s scenario', 'approved')",
        )
        .unwrap();
        let services = stand_ins(url.clone(), bucket);
        Some(Self {
            database,
            url,
            services,
        })
    }

    fn check(&self, branch: &str) -> Output {
        let keys = std::env::temp_dir().join(format!("{}.env", self.database));
        std::fs::write(
            &keys,
            format!(
                "NEON_BRANCH_ID={branch}\nDATABASE_URL=\"{}\"\nNEON_AUTH_BASE_URL={}/auth\n\
                 AWS_ENDPOINT_URL_S3={}\nAWS_REGION=eu-central-1\n\
                 AWS_ACCESS_KEY_ID=stand-in\nAWS_SECRET_ACCESS_KEY=stand-in-secret\n",
                self.url, self.services, self.services
            ),
        )
        .unwrap();
        let output = Command::new(env!("CARGO_BIN_EXE_check_shop"))
            .arg(&keys)
            .args(function())
            .output()
            .unwrap();
        std::fs::remove_file(keys).unwrap();
        output
    }

    fn count(&self, table: &str) -> i64 {
        connect_database(&self.url)
            .unwrap()
            .query_one(&format!("select count(*) from {table}"), &[])
            .unwrap()
            .get(0)
    }
}

impl Drop for Copy {
    fn drop(&mut self) {
        if let Ok(mut server) = connect_database(&local()) {
            let _ = server.batch_execute(&format!("drop database {} with (force)", self.database));
        }
    }
}

struct Request {
    method: String,
    path: String,
    cookie: String,
    signed: bool,
    body: Vec<u8>,
}

fn read(stream: &TcpStream) -> Option<Request> {
    let mut reader = BufReader::new(stream);
    let mut first = String::new();
    reader.read_line(&mut first).ok()?;
    let mut words = first.split_whitespace();
    let (method, target) = (words.next()?.to_string(), words.next()?.to_string());
    let mut headers = BTreeMap::new();
    loop {
        let mut line = String::new();
        reader.read_line(&mut line).ok()?;
        let Some((name, value)) = line.trim().split_once(':') else {
            break;
        };
        headers.insert(name.to_lowercase(), value.trim().to_string());
    }
    let length = headers
        .get("content-length")
        .and_then(|value| value.parse().ok())
        .unwrap_or(0);
    let mut body = vec![0; length];
    reader.read_exact(&mut body).ok()?;
    Some(Request {
        method,
        path: target.split('?').next()?.to_string(),
        cookie: headers.get("cookie").cloned().unwrap_or_default(),
        signed: target.contains("X-Amz-Signature=")
            || headers
                .get("authorization")
                .is_some_and(|value| value.starts_with("AWS4-HMAC-SHA256")),
        body,
    })
}

/// The folder of the function that Neon runs for the shop, once `npm ci` in both
/// functions and `build-wasm.sh` have run. The workflow that must have a Postgres
/// must have these too.
fn function() -> Option<String> {
    let functions = format!("{}/../platform/functions", env!("CARGO_MANIFEST_DIR"));
    let ready = ["shop", "socialsync"].iter().all(|name| {
        let folder = std::path::Path::new(&functions).join(name);
        folder.join("node_modules").exists() && folder.join("enedi_platform.wasm").exists()
    });
    let needed = std::env::var_os("ENEDI_REQUIRE_POSTGRES").is_some();
    (ready || needed).then(|| format!("{functions}/shop"))
}

type Answer = (u16, Vec<(&'static str, String)>, Vec<u8>);

/// Sign-in under `/auth`, and every other path is the bucket's.
fn stand_ins(database: String, bucket: Bucket) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let issuer = address.clone();
    let stored = Arc::new(Mutex::new(BTreeMap::<String, Vec<u8>>::new()));
    std::thread::spawn(move || {
        for mut stream in listener.incoming().map_while(Result::ok) {
            let (database, issuer, stored) = (database.clone(), issuer.clone(), stored.clone());
            std::thread::spawn(move || {
                let Some(request) = read(&stream) else {
                    return;
                };
                let (status, headers, body) = match request.path.strip_prefix("/auth/") {
                    Some(route) => sign_in(route, &request, &database, &issuer),
                    None => store(&request, &mut stored.lock().unwrap(), bucket),
                };
                let mut head = format!(
                    "HTTP/1.1 {status} -\r\nConnection: close\r\nContent-Length: {}\r\n",
                    body.len()
                );
                for (name, value) in headers {
                    head.push_str(&format!("{name}: {value}\r\n"));
                }
                let _ = stream.write_all(format!("{head}\r\n").as_bytes());
                let _ = stream.write_all(&body);
            });
        }
    });
    address
}

fn sign_in(route: &str, request: &Request, database: &str, issuer: &str) -> Answer {
    let body: Value = serde_json::from_slice(&request.body).unwrap_or_default();
    let mut db = connect_database(database).unwrap();
    let key = [7u8; 32];
    let id = |db: &mut postgres::Client| -> String {
        db.query_one(
            "select id::text from neon_auth.\"user\" where email = $1",
            &[&body["email"].as_str()],
        )
        .unwrap()
        .get(0)
    };
    match route {
        "sign-up/email" => {
            db.execute(
                "insert into neon_auth.\"user\" (name, email) values ($1, $2)",
                &[&body["name"].as_str(), &body["email"].as_str()],
            )
            .unwrap();
            (200, vec![], b"{}".to_vec())
        }
        "sign-in/email" => {
            let cookie = format!(
                "__Secure-neon-auth.session_token={}; Path=/; HttpOnly",
                id(&mut db)
            );
            (200, vec![("Set-Cookie", cookie)], b"{}".to_vec())
        }
        "get-session" => {
            let who = request.cookie.split('=').nth(1).unwrap_or_default();
            let now = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_secs();
            let token = eddsa_token(&key, who, issuer, now + 600);
            (200, vec![("set-auth-jwt", token)], b"{}".to_vec())
        }
        ".well-known/jwks.json" => (200, vec![], jwks(&key).to_string().into_bytes()),
        _ => (404, vec![], vec![]),
    }
}

fn store(request: &Request, stored: &mut BTreeMap<String, Vec<u8>>, bucket: Bucket) -> Answer {
    if !request.signed || bucket == Bucket::RefusesUploads && request.method == "PUT" {
        return (403, vec![], vec![]);
    }
    if request.method == "PUT" {
        let mut bytes = request.body.clone();
        if bucket == Bucket::ChangesPackages {
            bytes.push(0);
        }
        stored.insert(request.path.clone(), bytes);
        return (200, vec![], vec![]);
    }
    match stored.get(&request.path) {
        Some(bytes) => (200, vec![], bytes.clone()),
        None => (404, vec![], vec![]),
    }
}

fn base64url(bytes: &[u8]) -> String {
    enedi_core::platform::b64_encode(bytes)
        .replace('+', "-")
        .replace('/', "_")
        .trim_end_matches('=')
        .to_string()
}

fn eddsa_token(key: &[u8; 32], who: &str, issuer: &str, expires: u64) -> String {
    use ed25519_dalek::{Signer, SigningKey};
    let part = |value: Value| base64url(value.to_string().as_bytes());
    let signing = format!(
        "{}.{}",
        part(json!({"alg": "EdDSA", "typ": "JWT", "kid": "stand-in"})),
        part(json!({"sub": who, "iss": issuer, "exp": expires}))
    );
    let signature = SigningKey::from_bytes(key).sign(signing.as_bytes());
    format!("{signing}.{}", base64url(&signature.to_bytes()))
}

fn jwks(key: &[u8; 32]) -> Value {
    let public = ed25519_dalek::SigningKey::from_bytes(key).verifying_key();
    json!({"keys": [{
        "alg": "EdDSA", "crv": "Ed25519", "kty": "OKP", "kid": "stand-in",
        "x": base64url(public.as_bytes()),
    }]})
}

fn text(output: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}

#[test]
fn a_test_item_goes_through_the_whole_shop_on_a_copy() {
    let Some(copy) = Copy::make("whole", Bucket::Works) else {
        return;
    };
    let output = copy.check("br-copy-1");
    let said = text(&output);
    assert!(output.status.success(), "{said}");
    assert!(said.contains("The shop works on the copy"), "{said}");
    let programs = 1 + function().iter().count() as i64;
    assert_eq!(copy.count("public.shop_submissions"), 1 + 2 * programs);
    for hidden in ["stand-in-secret", "Bearer", "token="] {
        assert!(!said.contains(hidden), "{hidden} was printed: {said}");
    }
}

#[test]
fn everything_the_copy_lacks_is_named_at_once() {
    let Some(copy) = Copy::make("lacks", Bucket::Works) else {
        return;
    };
    connect_database(&copy.url)
        .unwrap()
        .batch_execute(
            "drop table public.news_posts cascade; drop table public.social_posts cascade",
        )
        .unwrap();
    let output = copy.check("br-copy-1");
    let said = text(&output);
    assert!(!output.status.success(), "{said}");
    for name in ["table public.news_posts", "table public.social_posts"] {
        assert!(said.contains(name), "{said}");
    }
    assert_eq!(copy.count("neon_auth.\"user\""), 0);
}

#[test]
fn a_bucket_that_loses_or_changes_a_package_fails_the_check() {
    for (name, bucket) in [
        ("refuses", Bucket::RefusesUploads),
        ("changes", Bucket::ChangesPackages),
    ] {
        let Some(copy) = Copy::make(name, bucket) else {
            return;
        };
        let output = copy.check("br-copy-1");
        assert!(!output.status.success(), "{name}: {}", text(&output));
        assert!(text(&output).contains("Stopped: "), "{}", text(&output));
    }
}

#[test]
fn another_branchs_database_is_refused_before_anything_is_written() {
    let Some(copy) = Copy::make("other", Bucket::Works) else {
        return;
    };
    connect_database(&local())
        .unwrap()
        .batch_execute(&format!(
            "alter database {} set neon.branch_id = 'br-falling-salad-bge6drs1'",
            copy.database
        ))
        .unwrap();
    let output = copy.check("br-copy-1");
    assert!(!output.status.success(), "{}", text(&output));
    assert!(
        text(&output).contains("Nothing was written"),
        "{}",
        text(&output)
    );
    assert_eq!(copy.count("neon_auth.\"user\""), 0);
    assert_eq!(copy.count("public.shop_submissions"), 1);
}

/// One function served from this checkout, the way Neon calls it.
struct Deployed {
    child: std::process::Child,
    url: String,
}

impl Deployed {
    fn start(name: &str, copy: &Copy, more: &[(&str, &str)]) -> Self {
        let folder = format!("{}/../platform/functions", env!("CARGO_MANIFEST_DIR"));
        let mut child = Command::new("node")
            .arg(format!("{folder}/serve.mjs"))
            .arg(name)
            .env("DATABASE_URL", &copy.url)
            .env("NEON_AUTH_BASE_URL", format!("{}/auth", copy.services))
            .env("AWS_REGION", "eu-central-1")
            .envs(more.iter().copied())
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap_or_else(|why| panic!("{name} did not start: {why}"));
        let mut url = String::new();
        BufReader::new(child.stdout.take().unwrap())
            .read_line(&mut url)
            .unwrap();
        assert!(url.starts_with("http://"), "{name} gave no address");
        let url = url.trim().to_string();
        Self { child, url }
    }

    fn post(&self, path: &str, headers: &[(&str, &str)], body: Value) -> (u16, Value) {
        let mut request = ureq::post(&format!("{}{path}", self.url));
        for (name, value) in headers {
            request = request.set(name, value);
        }
        let reply = match request.send_string(&body.to_string()) {
            Ok(reply) | Err(ureq::Error::Status(_, reply)) => reply,
            Err(why) => panic!("{path}: {why}"),
        };
        let status = reply.status();
        let text = reply.into_string().unwrap();
        (status, serde_json::from_str(&text).unwrap_or(Value::Null))
    }
}

impl Drop for Deployed {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn soon() -> u64 {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
    now.as_secs() + 600
}

#[test]
fn the_deployed_functions_say_why_a_session_is_refused() {
    let Some(copy) = Copy::make("sessions", Bucket::Works) else {
        return;
    };
    if function().is_none() {
        return;
    }
    let mut db = connect_database(&copy.url).unwrap();
    let mut account = |role: &str, banned: bool| -> String {
        let row = db.query_one(
            "insert into neon_auth.\"user\" (name, email, role, banned, \"emailVerified\")
             values ('Ada', $1, $2, $3, true) returning id::text",
            &[&format!("{role}-{banned}@example.com"), &role, &banned],
        );
        row.unwrap().get(0)
    };
    let (user, admin, banned) = (
        account("user", false),
        account("admin", false),
        account("admin", true),
    );
    let bearer = |who: &str, key: u8, issuer: &str, until: u64| {
        format!("Bearer {}", eddsa_token(&[key; 32], who, issuer, until))
    };
    let own = |who: &str| bearer(who, 7, &copy.services, soon());
    let refused = [
        (
            String::new(),
            "Sign in to use the store.",
            "sign in as a platform admin",
        ),
        (
            bearer(&admin, 7, &copy.services, 1),
            "Session expired.",
            "session expired",
        ),
        (
            "Bearer not-a-jwt".into(),
            "Invalid session.",
            "invalid token",
        ),
        (
            bearer(&admin, 8, &copy.services, soon()),
            "Invalid session.",
            "invalid token",
        ),
        (
            bearer(&admin, 7, "http://elsewhere", soon()),
            "Invalid session.",
            "invalid token",
        ),
    ];

    let shop = Deployed::start("shop", &copy, &[]);
    let sync = Deployed::start("socialsync", &copy, &[]);
    for (authorization, words, reason) in refused {
        let headers = [("Authorization", authorization.as_str())];
        let (status, said) = shop.post("/covers", &headers, json!({"ids": []}));
        assert_eq!((status, &said["error"]), (401, &json!(words)));
        let said = sync.post("/", &headers, json!({}));
        assert_eq!(
            said,
            (401, json!({"error": "unauthorized", "reason": reason}))
        );
    }
    let (status, said) = shop.post("/covers", &[("Authorization", &own(&banned))], json!({}));
    assert_eq!(
        (status, &said["error"]),
        (403, &json!("This account is banned."))
    );
    let (status, _) = shop.post(
        "/covers",
        &[("Authorization", &own(&user))],
        json!({"ids": []}),
    );
    assert_eq!(status, 200);
    for (who, answer) in [(&user, 401), (&banned, 401), (&admin, 200)] {
        let (status, said) = sync.post("/", &[("Authorization", &own(who))], json!({}));
        assert_eq!(status, answer, "{said}");
    }
}

/// The social networks, which answer in turn and note what they were asked.
fn networks(asked: Arc<Mutex<Vec<String>>>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        let mut feeds = 0;
        for mut stream in listener.incoming().map_while(Result::ok) {
            let Some(request) = read(&stream) else {
                continue;
            };
            let sent = String::from_utf8_lossy(&request.body);
            asked
                .lock()
                .unwrap()
                .push(format!("{} {sent}", request.path));
            let on = |part: &str| request.path.contains(part);
            let body = if on("getAuthorFeed") {
                feeds += 1;
                json!({"feed": [{"post": {
                    "uri": "at://did:plc:abc/app.bsky.feed.post/3kxyz",
                    "author": {"handle": "enedi.bsky.social", "displayName": format!("Enedi {feeds}")},
                    "record": {"text": "Dicebound is live", "createdAt": "2026-12-01T10:00:00Z"},
                }}]})
            } else if on("refresh_access_token") {
                json!({"access_token": "ig-fresh"})
            } else if on("media") {
                json!({"data": [{
                    "id": "a", "caption": "pic", "media_type": "IMAGE",
                    "media_url": "https://ig/a.jpg", "permalink": "https://instagram.com/p/a",
                    "timestamp": "2026-12-04T00:00:00+0000", "username": "enedi",
                }]})
            } else if on("token") {
                json!({"access_token": "tt-access", "refresh_token": "tt-refresh-2"})
            } else if on("video") {
                json!({"error": {"code": "ok"}, "data": {"videos": [{
                    "id": "v", "title": "Roll", "create_time": 1_764_547_200,
                    "share_url": "https://tiktok.com/v", "cover_image_url": "https://c",
                }]}})
            } else {
                Value::Null
            };
            let (status, body) = match body {
                Value::Null => (404, "missing".to_string()),
                body => (200, body.to_string()),
            };
            let _ = stream.write_all(
                format!(
                    "HTTP/1.1 {status} -\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}",
                    body.len()
                )
                .as_bytes(),
            );
        }
    });
    address
}

#[test]
fn the_deployed_sync_keeps_one_row_for_a_post_and_the_newest_tokens() {
    let Some(copy) = Copy::make("sync", Bucket::Works) else {
        return;
    };
    if function().is_none() {
        return;
    }
    let mut db = connect_database(&copy.url).unwrap();
    db.batch_execute(
        "update public.social_accounts set handle = 'enedi.bsky.social', enabled = true
         where platform in ('bluesky', 'instagram', 'tiktok', 'x')",
    )
    .unwrap();
    let asked = Arc::new(Mutex::new(Vec::new()));
    let networks = networks(asked.clone());
    let from_neon = [("x-neon-trigger-invocation-id", "sched-1")];
    let run = |more: &[(&str, &str)]| {
        let mut settings = vec![
            ("SOCIAL_STAND_IN", networks.as_str()),
            ("TIKTOK_CLIENT_KEY", "key"),
            ("TIKTOK_CLIENT_SECRET", "secret"),
        ];
        settings.extend(more);
        asked.lock().unwrap().clear();
        let sync = Deployed::start("socialsync", &copy, &settings);
        let (status, said) = sync.post("/", &from_neon, json!({}));
        assert_eq!(status, 200, "{said}");
        for network in ["bluesky", "instagram", "tiktok"] {
            assert_eq!(
                said["report"][network],
                json!({"ok": true, "posts": 1}),
                "{said}"
            );
        }
        assert_eq!(said["report"]["x"]["ok"], false);
        asked.lock().unwrap().join("\n")
    };

    run(&[
        ("INSTAGRAM_TOKEN", "ig-old"),
        ("TIKTOK_REFRESH_TOKEN", "tt-refresh-1"),
    ]);
    let mut kept = |name: &str| -> String {
        let row = db.query_one(
            "select value from public.platform_secrets where key = $1",
            &[&name],
        );
        row.unwrap().get(0)
    };
    assert_eq!(kept("instagram_token"), "ig-fresh");
    assert_eq!(kept("tiktok_refresh_token"), "tt-refresh-2");

    // The second time, only what the first one kept can sign in.
    let said = run(&[]);
    assert!(said.contains("ig-fresh"), "{said}");
    assert!(said.contains("tt-refresh-2"), "{said}");
    assert_eq!(copy.count("public.social_posts"), 3);
    let row = db
        .query_one(
            "select author, (select last_error from public.social_accounts where platform = 'x')
             from public.social_posts where platform = 'bluesky'",
            &[],
        )
        .unwrap();
    assert_eq!(row.get::<_, String>(0), "Enedi 2");
    let fault: String = row.get(1);
    assert!(fault.contains("Add X_BEARER_TOKEN"), "{fault}");
}
