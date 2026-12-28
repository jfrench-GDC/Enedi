//! Account and permission decisions.
//!
//! Neon Auth, SQL, and HTTP supply facts: role, banned, email verification,
//! and owner ids. This module decides admin, listing access, and who may
//! manage accounts. Postgres `is_admin_user` / `is_platform_admin` remain a
//! database guard for row-level security; Studio and service callers ask here.

use crate::auth::HttpReject;

/// Match `accounts_store.sql` `is_admin_user`: strip spaces, split on commas,
/// and require the exact role `admin`.
pub fn role_includes_admin(role: &str) -> bool {
    role.replace(' ', "").split(',').any(|part| part == "admin")
}

/// Platform admin: the admin role, and not banned. Banned admins lose it.
pub fn is_admin_user(role: &str, banned: bool) -> bool {
    !banned && role_includes_admin(role)
}

pub fn is_platform_admin(role: &str, banned: bool) -> bool {
    is_admin_user(role, banned)
}

pub fn require_platform_admin(role: &str, banned: bool) -> Result<(), HttpReject> {
    if is_platform_admin(role, banned) {
        Ok(())
    } else {
        Err(HttpReject::new(403, "Admins only."))
    }
}

pub fn require_verified_account(email_verified: bool) -> Result<(), HttpReject> {
    if email_verified {
        Ok(())
    } else {
        Err(HttpReject::new(
            403,
            "Verify your email before submitting to the store.",
        ))
    }
}

/// Prefer role facts when the adapter supplied them. A leftover `admin`
/// boolean is accepted only when role is absent, and a ban still clears it.
pub fn decided_admin(role: Option<&str>, admin_flag: bool, banned: bool) -> bool {
    match role {
        Some(role) if !role.is_empty() => is_admin_user(role, banned),
        _ => admin_flag && !banned,
    }
}

/// RLS `sellers_and_admins_read`: the owner, or a platform admin.
pub fn may_read_submission(caller_id: &str, owner_id: &str, role: &str, banned: bool) -> bool {
    !caller_id.is_empty() && (caller_id == owner_id || is_platform_admin(role, banned))
}

pub fn may_read_review_queue(role: &str, banned: bool) -> bool {
    is_platform_admin(role, banned)
}

pub fn may_manage_accounts(role: &str, banned: bool) -> bool {
    is_platform_admin(role, banned)
}

pub fn may_list_own_submissions(caller_id: &str, owner_id: &str) -> bool {
    !caller_id.is_empty() && caller_id == owner_id
}
