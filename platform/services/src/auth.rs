//! Auth rejection reasons for shop and socialsync.
//!
//! Messages match the deployed Node functions so a later adapter swap keeps
//! the same HTTP JSON bodies.

use crate::jwt::{JwtFailure, JwtVerifier};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SellerProfile {
    pub name: String,
    pub email_verified: bool,
    pub created_at: String,
    pub banned: bool,
    pub admin: bool,
    pub approved: i64,
    pub rejected: i64,
    pub reports: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShopCaller {
    pub id: String,
    pub profile: SellerProfile,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpReject {
    pub status: u16,
    pub error: String,
}

impl HttpReject {
    pub fn new(status: u16, error: impl Into<String>) -> Self {
        Self {
            status,
            error: error.into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SocialCaller {
    Schedule,
    Admin(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SocialAuth {
    pub caller: Option<SocialCaller>,
    pub reason: Option<String>,
}

/// Shop caller: Bearer JWT, then seller profile, then ban.
pub fn decide_shop_caller(
    authorization: &str,
    jwks_configured: bool,
    verifier: &dyn JwtVerifier,
    now_unix: i64,
    profile: impl FnOnce(&str) -> Option<SellerProfile>,
) -> Result<ShopCaller, HttpReject> {
    if !authorization.to_ascii_lowercase().starts_with("bearer ") || !jwks_configured {
        return Err(HttpReject::new(401, "Sign in to use the store."));
    }
    let token = authorization.get(7..).unwrap_or("").trim();
    let claims = match verifier.verify(token, now_unix) {
        Ok(claims) => claims,
        Err(JwtFailure::Expired) => return Err(HttpReject::new(401, "Session expired.")),
        Err(JwtFailure::Invalid) => return Err(HttpReject::new(401, "Invalid session.")),
    };
    let Some(sub) = claims.sub else {
        return Err(HttpReject::new(401, "Invalid session."));
    };
    let Some(profile) = profile(&sub) else {
        return Err(HttpReject::new(401, "Account not found."));
    };
    if profile.banned {
        return Err(HttpReject::new(403, "This account is banned."));
    }
    Ok(ShopCaller { id: sub, profile })
}

pub fn require_verified_email(caller: &ShopCaller) -> Result<(), HttpReject> {
    if !caller.profile.email_verified {
        return Err(HttpReject::new(
            403,
            "Verify your email before submitting to the store.",
        ));
    }
    Ok(())
}

pub fn require_admin(caller: &ShopCaller) -> Result<(), HttpReject> {
    if caller.profile.banned || !caller.profile.admin {
        return Err(HttpReject::new(403, "Admins only."));
    }
    Ok(())
}

/// Socialsync: schedule trigger header, otherwise an admin JWT.
pub fn decide_social_caller(
    trigger_invocation_id: Option<&str>,
    authorization: &str,
    jwks_configured: bool,
    verifier: &dyn JwtVerifier,
    now_unix: i64,
    is_admin: impl FnOnce(&str) -> bool,
) -> SocialAuth {
    if trigger_invocation_id.is_some_and(|id| !id.is_empty()) {
        return SocialAuth {
            caller: Some(SocialCaller::Schedule),
            reason: None,
        };
    }
    if !authorization.to_ascii_lowercase().starts_with("bearer ") {
        return SocialAuth {
            caller: None,
            reason: Some("sign in as a platform admin".into()),
        };
    }
    if !jwks_configured {
        return SocialAuth {
            caller: None,
            reason: Some("AUTH_BASE_URL is not set on this function".into()),
        };
    }
    let token = authorization.get(7..).unwrap_or("").trim();
    let claims = match verifier.verify(token, now_unix) {
        Ok(claims) => claims,
        Err(JwtFailure::Expired) => {
            return SocialAuth {
                caller: None,
                reason: Some("session expired".into()),
            };
        }
        Err(JwtFailure::Invalid) => {
            return SocialAuth {
                caller: None,
                reason: Some("invalid token".into()),
            };
        }
    };
    let Some(sub) = claims.sub else {
        return SocialAuth {
            caller: None,
            reason: Some("invalid token".into()),
        };
    };
    if is_admin(&sub) {
        SocialAuth {
            caller: Some(SocialCaller::Admin(sub)),
            reason: None,
        }
    } else {
        SocialAuth {
            caller: None,
            reason: Some("not a platform admin".into()),
        }
    }
}
