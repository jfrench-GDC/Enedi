//! A database for tests that need Postgres, with the store's own schema.
//!
//! `ENEDI_TEST_POSTGRES` names the server, and the local socket is the default.
//! `DATABASE_URL` is never read: these tests hide tables and delete rows, and
//! that variable may name the live store. `ENEDI_REQUIRE_POSTGRES` makes a
//! missing server a failure, so a workflow that provides one cannot pass
//! without using it.

use std::collections::BTreeSet;
use std::sync::Mutex;

use postgres::Client;

use super::neon::connect;

const LOCAL: &str = "postgresql://ubuntu@/postgres?host=/var/run/postgresql&sslmode=disable";

/// The address of the database `name` and a connection to it. The first caller
/// makes it afresh. None where no server listens.
pub fn open(name: &'static str) -> Option<(String, Client)> {
    static MADE: Mutex<BTreeSet<&str>> = Mutex::new(BTreeSet::new());
    let mut made = MADE.lock().unwrap_or_else(|err| err.into_inner());
    let server = std::env::var("ENEDI_TEST_POSTGRES").unwrap_or_else(|_| LOCAL.into());
    let mut admin = match connect(&server) {
        Ok(admin) => admin,
        Err(err) if std::env::var_os("ENEDI_REQUIRE_POSTGRES").is_some() => {
            panic!("these tests must have a Postgres: {err}")
        }
        Err(_) => return None,
    };
    let database = format!("enedi_test_{name}");
    let url = server.replacen("/postgres?", &format!("/{database}?"), 1);
    assert_ne!(
        url, server,
        "ENEDI_TEST_POSTGRES must name the postgres database"
    );
    let fresh = !made.contains(name);
    if fresh {
        for sql in [
            format!("drop database if exists {database} with (force)"),
            format!("create database {database}"),
        ] {
            admin.batch_execute(&sql).expect("a fresh test database");
        }
    }
    let mut client = connect(&url).expect("the test database");
    if fresh {
        for sql in [
            include_str!("../../tests/accounts.sql"),
            include_str!("../../../platform/schema.sql"),
            include_str!("../../../platform/accounts_store.sql"),
        ] {
            client.batch_execute(sql).expect("the store's schema");
        }
        made.insert(name);
    }
    Some((url, client))
}
