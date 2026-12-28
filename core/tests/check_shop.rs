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

/// The deployed function's folder, once `npm ci` and `build-wasm.sh` have run.
/// The workflow that must have a Postgres must have this too.
fn function() -> Option<String> {
    let folder = format!("{}/../platform/functions/shop", env!("CARGO_MANIFEST_DIR"));
    let ready = std::path::Path::new(&folder).join("node_modules").exists()
        && std::path::Path::new(&folder)
            .join("enedi_platform.wasm")
            .exists();
    (ready || std::env::var_os("ENEDI_REQUIRE_POSTGRES").is_some()).then_some(folder)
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
