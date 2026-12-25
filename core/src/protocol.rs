//! Client protocol shared by the host, Studio, and the browser desks.
//!
//! Command schema stays the executor's schema 1. The client protocol is a
//! separate number: a page that speaks a different client version must refuse
//! to send commands rather than guess.

use serde::{Deserialize, Serialize};

use crate::executor::COMMAND_SCHEMA;

/// Browser and host client protocol. Bump only with a recorded compatibility note.
pub const CLIENT_PROTOCOL: u32 = 1;

/// Header the browser sends on every table request.
pub const CLIENT_HEADER: &str = "X-Enedi-Client";

/// What `GET /api/protocol` returns.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProtocolHello {
    pub schema: i64,
    pub client: u32,
}

impl ProtocolHello {
    pub fn current() -> Self {
        Self {
            schema: COMMAND_SCHEMA,
            client: CLIENT_PROTOCOL,
        }
    }
}

/// `None` when the page and the table agree. Otherwise a sentence the desk can show.
pub fn mismatch_message(host: &ProtocolHello, client: u32) -> Option<String> {
    if host.schema != COMMAND_SCHEMA {
        return Some(format!(
            "This table speaks command schema {}. This page speaks schema {}.",
            host.schema, COMMAND_SCHEMA
        ));
    }
    if host.client != client {
        return Some(format!(
            "This table speaks client {}. Reload a page that speaks client {}.",
            host.client, client
        ));
    }
    None
}

/// Play and GM commands the browser stamps with an id.
pub fn tracks_command(path: &str, op: Option<&str>) -> bool {
    if path == "/api/act" {
        return true;
    }
    path == "/api/gm/act"
        && matches!(
            op,
            Some("end_turn" | "procedure_answer" | "procedure_cancel")
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matching_hello_is_accepted() {
        assert_eq!(
            mismatch_message(&ProtocolHello::current(), CLIENT_PROTOCOL),
            None
        );
    }

    #[test]
    fn a_different_client_version_is_refused() {
        let host = ProtocolHello {
            schema: COMMAND_SCHEMA,
            client: CLIENT_PROTOCOL + 1,
        };
        let message = mismatch_message(&host, CLIENT_PROTOCOL).expect("mismatch");
        assert!(message.contains("client"));
        assert!(message.contains(&(CLIENT_PROTOCOL + 1).to_string()));
    }

    #[test]
    fn a_different_command_schema_is_refused() {
        let host = ProtocolHello {
            schema: COMMAND_SCHEMA + 1,
            client: CLIENT_PROTOCOL,
        };
        let message = mismatch_message(&host, CLIENT_PROTOCOL).expect("mismatch");
        assert!(message.contains("schema"));
    }

    #[test]
    fn only_play_and_named_gm_ops_are_tracked() {
        assert!(tracks_command("/api/act", None));
        assert!(tracks_command("/api/gm/act", Some("end_turn")));
        assert!(!tracks_command("/api/gm/act", Some("nudge")));
        assert!(!tracks_command("/api/turn", None));
    }
}
