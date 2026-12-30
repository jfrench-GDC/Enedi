//! What the store itself lets each account do to Shop listings. The app shows
//! the buttons to admins only, but it is the database that has to refuse.

use enedi_core::platform::connect_database;
use postgres::Client;
use serde_json::Value;

const ADMIN: &str = "00000000-0000-0000-0000-00000000000a";
const PLAYER: &str = "00000000-0000-0000-0000-00000000000b";
const BANNED: &str = "00000000-0000-0000-0000-00000000000c";
const LISTED: &str = "11111111-1111-1111-1111-111111111111";
const WAITING: &str = "22222222-2222-2222-2222-222222222222";

struct Store {
    server: String,
    name: String,
    db: Option<Client>,
}

impl Store {
    /// None where no Postgres listens, unless one is required.
    fn open(test: &str) -> Option<Self> {
        let server = std::env::var("ENEDI_TEST_POSTGRES").unwrap_or_else(|_| {
            "postgresql://ubuntu@/postgres?host=/var/run/postgresql&sslmode=disable".into()
        });
        let mut admin = match connect_database(&server) {
            Ok(admin) => admin,
            Err(err) if std::env::var_os("ENEDI_REQUIRE_POSTGRES").is_some() => {
                panic!("these tests must have a Postgres: {err}")
            }
            Err(_) => return None,
        };
        let name = format!("enedi_listings_{test}_{}", std::process::id());
        admin
            .batch_execute(&format!("create database {name}"))
            .unwrap();
        let mut db = connect_database(&server.replace("/postgres?", &format!("/{name}?"))).unwrap();
        for sql in [
            include_str!("accounts.sql"),
            include_str!("../../platform/schema.sql"),
            include_str!("../../platform/accounts_store.sql"),
            // The live store has the first version of this file already.
            include_str!("../../platform/accounts_store.sql"),
        ] {
            db.batch_execute(sql).expect("the store's schema");
        }
        db.batch_execute(&format!(
            "create or replace function auth.user_id() returns text language sql stable
               as $$ select nullif(current_setting('test.account', true), '') $$;
             grant usage on schema auth to anonymous, authenticated;
             insert into neon_auth.\"user\" (id, name, role, banned) values
               ('{ADMIN}', 'Admin', 'admin', false), ('{PLAYER}', 'Player', 'user', false),
               ('{BANNED}', 'Banned', 'admin', true);
             insert into public.shop_submissions (id, owner_id, kind, item_id, title, status) values
               ('{LISTED}', 'seller', 'scenario', 'fog', 'Fog', 'approved'),
               ('{WAITING}', 'seller', 'scenario', 'mist', 'Mist', 'pending');"
        ))
        .unwrap();
        Some(Self {
            server,
            name,
            db: Some(db),
        })
    }

    fn db(&mut self) -> &mut Client {
        self.db.as_mut().unwrap()
    }

    /// Run `sql` the way the Data API does for this account.
    fn as_account(&mut self, account: &str, sql: &str) -> Result<(), String> {
        let role = if account.is_empty() {
            "anonymous"
        } else {
            "authenticated"
        };
        let db = self.db();
        db.batch_execute(&format!("set test.account = '{account}'; set role {role}"))
            .unwrap();
        let result = db.batch_execute(sql).map_err(|err| {
            err.as_db_error()
                .map_or_else(|| err.to_string(), |db| db.code().code().to_string())
        });
        db.batch_execute("reset role; set test.account = ''")
            .unwrap();
        result
    }

    fn json(&mut self, sql: &str) -> Value {
        let text: String = self
            .db()
            .query_one(
                &format!("select (select to_jsonb(r) from ({sql}) r)::text"),
                &[],
            )
            .unwrap()
            .get(0);
        serde_json::from_str(&text).unwrap()
    }
}

impl Drop for Store {
    fn drop(&mut self) {
        self.db.take();
        if let Ok(mut admin) = connect_database(&self.server) {
            let _ = admin.batch_execute(&format!("drop database {} with (force)", self.name));
        }
    }
}

fn hide(id: &str, hide: bool) -> String {
    format!("select public.admin_hide_catalog('scenario', '{id}', {hide})")
}

fn edit_listing(id: &str) -> String {
    format!(
        "select public.admin_edit_listing('{id}', 'Fog Chapel', 'New words', '{{\"author\": \"Mira\"}}', 450, 'GBP', null)"
    )
}

#[test]
fn only_an_admin_account_changes_the_shop() {
    let Some(mut store) = Store::open("roles") else {
        return;
    };
    let edit_catalog =
        "select public.admin_edit_catalog('scenario', 'ember-hollow', 'X', null, null, null, null, null)";
    for account in ["", PLAYER, BANNED] {
        for sql in [
            hide("ember-hollow", true).as_str(),
            edit_catalog,
            edit_listing(LISTED).as_str(),
            "select public.admin_add_picture('abc')",
            "insert into public.shop_catalog (kind, item_id, hidden) values ('scenario', 'x', true)",
            "insert into public.shop_pictures (data) values ('abc')",
            "update public.shop_submissions set title = 'X'",
            "delete from public.shop_edits",
        ] {
            assert_eq!(
                store.as_account(account, sql),
                Err("42501".into()),
                "{account:?} got through with: {sql}"
            );
        }
    }
    let left = store.json(
        "select (select count(*) from public.shop_catalog) + (select count(*) from public.shop_edits)
           + (select count(*) from public.shop_pictures) as rows,
           (select title from public.shop_submissions where item_id = 'fog') as title",
    );
    assert_eq!(left["rows"], 0);
    assert_eq!(left["title"], "Fog");
    // An admin goes through the functions too, so every change is recorded.
    assert_eq!(
        store.as_account(ADMIN, "delete from public.shop_edits"),
        Err("42501".into())
    );
}

#[test]
fn hiding_and_editing_a_built_in_item_is_public_and_recorded() {
    let Some(mut store) = Store::open("catalog") else {
        return;
    };
    store
        .as_account(ADMIN, &hide("ember-hollow", true))
        .unwrap();
    store
        .as_account(
            ADMIN,
            "select public.admin_edit_catalog('scenario', 'ember-hollow', 'The Last Ember', null, null,
               450, 'GBP', public.admin_add_picture('abc'))",
        )
        .unwrap();
    store
        .as_account(
            "",
            "select * from public.shop_catalog; select id, data from public.shop_pictures",
        )
        .expect("everyone sees what the Shop shows");
    let row = store.json("select * from public.shop_catalog");
    assert_eq!(row["hidden"], true, "an edit leaves it hidden");
    assert_eq!(row["title"], "The Last Ember");
    assert_eq!(row["summary"], Value::Null, "still the game's own");
    assert!(row["picture_id"].is_string());

    store
        .as_account(ADMIN, &hide("ember-hollow", false))
        .unwrap();
    let row = store.json("select * from public.shop_catalog");
    assert_eq!(row["hidden"], false);
    assert_eq!(row["title"], "The Last Ember", "coming back keeps the edit");
    let edits = store.json(&format!(
        "select count(*) as n, bool_and(actor_id = '{ADMIN}') as by_admin from public.shop_edits"
    ));
    assert_eq!(edits["n"], 3);
    assert_eq!(edits["by_admin"], true);
    assert!(
        store
            .as_account(PLAYER, "select actor_id from public.shop_edits")
            .is_ok(),
        "the row rule, not the grant, keeps players out"
    );
}

#[test]
fn editing_a_sellers_listing_keeps_what_it_said_before() {
    let Some(mut store) = Store::open("seller") else {
        return;
    };
    assert_eq!(
        store.as_account(ADMIN, &edit_listing(WAITING)),
        Err("P0002".into()),
        "work that waits for review is not a listing"
    );
    store.as_account(ADMIN, &edit_listing(LISTED)).unwrap();
    store.as_account(ADMIN, &edit_listing(LISTED)).unwrap();
    let shown = store.json("select * from public.shop_listings");
    assert_eq!(shown["title"], "Fog Chapel");
    assert_eq!(shown["price_minor"], 450);
    assert_eq!(shown["credits"]["author"], "Mira");
    let edit = store.json("select before, after, count(*) over () as n from public.shop_edits");
    assert_eq!(edit["n"], 1, "saving the same words again records nothing");
    assert_eq!(edit["before"]["title"], "Fog");
    assert_eq!(edit["after"]["title"], "Fog Chapel");
    let event = store.json("select action, note, actor_id from public.shop_events");
    assert_eq!(event["action"], "edited");
    assert_eq!(event["note"], "title, summary, credits, price");
    assert_eq!(event["actor_id"], ADMIN);
}
