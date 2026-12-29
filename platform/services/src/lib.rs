//! Shop and socialsync service logic.
//!
//! Decisions live here. Deployed Node functions remain the Neon, S3, and live
//! HTTP adapters for this slice. Test providers stand in for those adapters.
//! Node calls `bridge::call` through the wasm32 module in the function zip.

pub mod accounts;
pub mod auth;
pub mod bridge;
pub mod http;
pub mod jwt;
pub mod memory;
pub mod shop;
pub mod social;
pub mod time;
pub mod wasm;

pub use accounts::{
    decided_admin, is_admin_user, is_platform_admin, may_manage_accounts, may_read_review_queue,
    may_read_submission, require_platform_admin, role_includes_admin,
};
pub use auth::{
    decide_shop_caller, decide_social_caller, SellerProfile, ShopCaller, SocialAuth, SocialCaller,
};
pub use enedi_core::packages;
pub use jwt::{Hs256Verifier, JwtClaims, JwtFailure, JwtVerifier, ReportedVerifier};
pub use shop::ai::{AiReviewer, FixedAiReviewer, UnavailableAiReviewer};
pub use shop::checks::{
    clean_credits, clean_declarations, fingerprint, read_package, sha256_hex, Rejected,
};
