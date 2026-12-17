//! Check, cost, and modifier arithmetic shared by rehearsal and live play.
//!
//! Rehearsal walks an authoring case. The campaign executor walks a procedure
//! document. Both ask here for the margin, whether that margin succeeds, whether
//! a payment fits a balance, and how a modifier changes a total.

use crate::model::Rel;

/// Best matching set whose face (height) meets `min_height`.
///
/// Width is how many dice share that face (at least 2). Height is the face.
/// When several sets qualify, the widest wins, then the tallest. No set returns
/// `None`.
pub fn matching_set(faces: &[i64], min_height: i64) -> Option<(i64, i64)> {
    let mut counts = std::collections::BTreeMap::<i64, i64>::new();
    for &face in faces {
        *counts.entry(face).or_insert(0) += 1;
    }
    let mut found: Vec<(i64, i64)> = counts
        .into_iter()
        .filter(|(_, width)| *width >= 2)
        .filter(|(height, _)| *height >= min_height)
        .map(|(height, width)| (width, height))
        .collect();
    found.sort_by(|left, right| right.0.cmp(&left.0).then(right.1.cmp(&left.1)));
    found.into_iter().next()
}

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

/// `left` compared with `right` under the authoring relation.
pub fn holds(op: Rel, left: i64, right: i64) -> bool {
    match op {
        Rel::Eq => left == right,
        Rel::Gt => left > right,
        Rel::Lt => left < right,
        Rel::Gte => left >= right,
        Rel::Lte => left <= right,
    }
}

/// `left + right`, or `None` when the addition overflows.
pub fn checked_add(left: i64, right: i64) -> Option<i64> {
    left.checked_add(right)
}

/// A payment fits when `have - need` does not pass below `low`.
pub fn can_afford(have: i64, need: i64, low: i64) -> bool {
    have.checked_sub(need).is_some_and(|left| left >= low)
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

    #[test]
    fn a_payment_and_a_modifier_use_the_same_bounds_as_a_check() {
        assert!(holds(Rel::Gte, 3, 1));
        assert!(!holds(Rel::Gte, 0, 1));
        assert_eq!(checked_add(10, 1), Some(11));
        assert_eq!(checked_add(i64::MAX, 1), None);
        assert!(can_afford(3, 1, 0));
        assert!(!can_afford(3, 4, 0));
        assert!(!can_afford(i64::MIN, 1, i64::MIN));
    }

    #[test]
    fn a_matching_set_picks_width_then_height_at_the_difficulty() {
        assert_eq!(matching_set(&[7, 7, 7, 2, 9], 5), Some((3, 7)));
        assert_eq!(matching_set(&[2, 2, 2, 9], 5), None);
        assert_eq!(matching_set(&[2, 2, 2, 7, 7], 5), Some((2, 7)));
        assert_eq!(matching_set(&[6, 3, 7, 1], 0), None);
        assert_eq!(matching_set(&[2, 9, 2, 6], 0), Some((2, 2)));
    }
}
