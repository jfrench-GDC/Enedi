//! The check decision shared by rehearsal and the live executor.
//!
//! A check's margin is the total minus the target. It succeeds when that
//! margin is at least zero. Rehearsal still walks an authoring case, and the
//! executor still walks a campaign procedure. Both ask here before they record
//! the result.

/// `total - against`, or an error when the subtraction overflows.
pub fn margin(total: i64, against: i64) -> Result<i64, String> {
    total
        .checked_sub(against)
        .ok_or_else(|| "Margin overflow".to_string())
}

/// A check succeeds when its margin is zero or positive.
pub fn succeeds(margin: i64) -> bool {
    margin >= 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_check_succeeds_at_the_target_and_fails_one_below() {
        assert_eq!(margin(15, 15).unwrap(), 0);
        assert!(succeeds(margin(15, 15).unwrap()));
        assert_eq!(margin(14, 15).unwrap(), -1);
        assert!(!succeeds(margin(14, 15).unwrap()));
        assert!(margin(i64::MIN, 1).is_err());
    }
}
