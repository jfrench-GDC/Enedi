//! Studio saves a place for a table before its host starts. The first built-in
//! game on a computer has to begin beside that place, on the Rust rules.

use std::path::Path;

use enedi_core::catalogue_play::live::{LiveTable, Opening, Stop};
use enedi_core::scenario_seed::campaign_from_scenario;
use enedi_core::store::Store;

const TABLE: &str = "ember-hollow";

fn open(scenario: &Path, database: &str) {
    let table = LiveTable::open(&Opening {
        scenario,
        database,
        table: TABLE,
        fresh: false,
        seed: Some("5"),
        options: &[],
        ai: None,
    });
    match table {
        Ok(_) => {}
        Err(Stop::Elsewhere(why)) => panic!("it needs the Python worker: {why}"),
        Err(Stop::Failed(why)) => panic!("{why}"),
    }
}

#[test]
fn the_first_built_in_game_begins_beside_the_place_studio_keeps_for_it() {
    let folder = std::env::temp_dir().join(format!("enedi-first-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let database = folder.join("studio.sqlite").to_string_lossy().into_owned();
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let scenario = root.join("../engine/scenarios/ember_hollow.yaml");
    let place = campaign_from_scenario(&scenario, TABLE).unwrap();
    let mut store = Store::open(&database).unwrap();
    store.save_snapshot(&place).unwrap();
    store.close().map_err(|err| err.1).unwrap();
    open(&scenario, &database);
    // The game that began goes on.
    open(&scenario, &database);
    let store = Store::open(&format!("{database}.catalog.sqlite")).unwrap();
    let game = store.campaign_head(TABLE, TABLE).unwrap().unwrap();
    let saved = store.load_snapshot(&game).unwrap();
    assert_eq!(saved["runtime"]["executor"], "rust");
    let _ = std::fs::remove_dir_all(&folder);
}
