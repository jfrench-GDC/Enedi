//! Optional graph mirror behind the campaign store.
//!
//! SQLite stays authoritative. A missing mirror is a no-op. A mirror error after
//! a successful commit never rolls the campaign back or changes the receipt.

use crate::store::{CampaignRecord, EntityRecord};

/// Dual-write target for campaign graph rows. Implementations must not own play.
pub trait GraphMirror: Send {
    fn sync_campaign(
        &mut self,
        campaign: &CampaignRecord,
        entities: &[EntityRecord],
    ) -> Result<(), String>;
}

/// Call the mirror after SQLite has already committed. Errors are discarded.
pub fn mirror_after_commit(
    mirror: &mut Option<Box<dyn GraphMirror>>,
    campaign: &CampaignRecord,
    entities: &[EntityRecord],
) {
    if let Some(target) = mirror.as_mut() {
        let _ = target.sync_campaign(campaign, entities);
    }
}
