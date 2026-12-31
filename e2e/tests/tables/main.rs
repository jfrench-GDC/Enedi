//! Live tables: players and a GM in separate browsers, on a native host. Build both sides first:
//! `cargo build --locked --manifest-path core/Cargo.toml --bin enedi_host` and `bash studio/web/build.sh`.

mod adventure;
mod desk;
mod ids;
mod reconnect;
mod stop;

use enedi_browser::in_every_browser;

use adventure::a_shipped_adventure_is_kept_through_a_restart;
use ids::the_browser_reuses_a_player_id_a_gm_id_and_every_outstanding_id;
use reconnect::two_players_and_a_gm_keep_their_table_through_a_failed_save_and_a_restart;
use stop::a_player_stops_the_gms_reply_and_asks_again;

in_every_browser!(
    // Requirement 22.
    the_browser_reuses_a_player_id_a_gm_id_and_every_outstanding_id,
    a_player_stops_the_gms_reply_and_asks_again,
    two_players_and_a_gm_keep_their_table_through_a_failed_save_and_a_restart,
    a_shipped_adventure_is_kept_through_a_restart,
);
