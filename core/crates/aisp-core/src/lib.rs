//! AISP Core - parsing, validation and rule verification for AI Symbolic Protocol
//!
//! - [`parser`] reads AISP 5.1 documents into the [`ast`].
//! - [`semantic`] computes the density δ and the quality tier.
//! - [`rule_verification`] has Z3 prove or refute the `⟦Γ⟧` rules.
//! - [`validator`] combines them into one verdict.

pub mod ast;
pub mod error;
pub mod parser;
pub mod rule_verification;
pub mod semantic;
pub mod symbols;
pub mod validator;

pub use ast::*;
pub use error::*;
pub use parser::*;
pub use semantic::*;
pub use validator::*;

/// AISP version supported by this implementation
pub const AISP_VERSION: &str = "5.1";

/// Maximum supported document size (1MB)
pub const MAX_DOCUMENT_SIZE: usize = 1024 * 1024;

/// Quality tier thresholds
pub mod tier_thresholds {
    pub const PLATINUM: f64 = 0.75;
    pub const GOLD: f64 = 0.60;
    pub const SILVER: f64 = 0.40;
    pub const BRONZE: f64 = 0.20;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_version() {
        assert_eq!(AISP_VERSION, "5.1");
    }
}
