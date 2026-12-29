//! Validation Configuration and Result Types
//!
//! Defines core types for AISP document validation configuration,
//! results, and quality assessment following SRP architecture.

use crate::ast::canonical::CanonicalAispDocument as AispDocument;
use crate::error::*;
use crate::rule_verification::RuleVerificationReport;
use crate::semantic::{Density, QualityTier};
use crate::MAX_DOCUMENT_SIZE;
use std::time::Duration;

/// Validation configuration options
#[derive(Debug, Clone)]
pub struct ValidationConfig {
    /// Maximum document size in bytes
    pub max_document_size: usize,
    /// Strict mode enables additional validations
    pub strict_mode: bool,
    /// Include detailed timing information
    pub include_timing: bool,
    /// Include AST in result (for debugging)
    pub include_ast: bool,
    /// Reject a document whose density δ is below the Bronze tier, as the specification
    /// requires. On by default; without it, only the syntax counts.
    pub require_density: bool,
    /// Enable formal verification with Z3
    pub enable_formal_verification: bool,
    /// Z3 verification timeout, per rule. The whole document gets ten times this.
    pub z3_timeout: Duration,
    /// Strict formal verification mode - failures cause validation to fail instead of warnings.
    /// With `enable_formal_verification`, a document is then valid only if it parsed completely
    /// and every `⟦Γ⟧` rule was proved. A refuted rule fails the document in either mode.
    pub strict_formal_verification: bool,
    /// Accept a document even if the parser had to drop part of it; the result then
    /// describes only what was read, and `parse_errors` lists the rest. The densities and
    /// the tier are measures of the whole text all the same. Off by default.
    /// Strict formal verification rejects such a document regardless.
    pub allow_partial_parse: bool,
}

impl Default for ValidationConfig {
    fn default() -> Self {
        Self {
            max_document_size: MAX_DOCUMENT_SIZE,
            strict_mode: false,
            include_timing: false,
            include_ast: false,
            require_density: true,
            enable_formal_verification: false,
            z3_timeout: Duration::from_secs(30),
            strict_formal_verification: true, // Default to strict mode for sound verification
            allow_partial_parse: false,
        }
    }
}

/// Complete validation result
#[derive(Debug, Clone)]
pub struct ValidationResult {
    /// Document is valid
    pub valid: bool,
    /// Quality tier
    pub tier: QualityTier,
    /// Tier symbol
    pub tier_symbol: String,
    /// Tier name
    pub tier_name: String,
    /// Tier numeric value (0-4)
    pub tier_value: u8,
    /// Semantic density (δ), which gives the tier; see [`Density`]
    pub delta: f64,
    /// Share of the tokens that are AISP symbols
    pub pure_density: f64,
    /// Share of the document's statements that could not be read
    pub ambiguity: f64,
    /// Validation mode
    pub mode: String,
    /// Document size in bytes
    pub document_size: usize,
    /// Parsing timing
    pub parse_time: Option<Duration>,
    /// Total validation timing
    pub total_time: Option<Duration>,
    /// Parsed AST (if requested)
    pub ast: Option<AispDocument>,
    /// Solver verdict on each `⟦Γ⟧` rule (when formal verification is enabled)
    pub rule_verification: Option<RuleVerificationReport>,
    /// Parse errors. The parser recovers by dropping what it cannot read, so if
    /// this is non-empty the other results describe only part of the document.
    pub parse_errors: Vec<String>,
    /// All warnings collected
    pub warnings: Vec<AispWarning>,
    /// Error details (if validation failed)
    pub error: Option<AispError>,
}

impl ValidationResult {
    /// Create a failed validation result
    pub fn failed(error: AispError, document_size: usize) -> Self {
        Self {
            valid: false,
            tier: QualityTier::Reject,
            tier_symbol: "⊘".to_string(),
            tier_name: "Reject".to_string(),
            tier_value: 0,
            delta: 0.0,
            pure_density: 0.0,
            ambiguity: 1.0,
            mode: "rust-pure".to_string(),
            document_size,
            parse_time: None,
            total_time: None,
            ast: None,
            rule_verification: None,
            parse_errors: Vec::new(),
            warnings: Vec::new(),
            error: Some(error),
        }
    }

    /// The result for a document that was read. With `require_density` it is valid
    /// only if its tier is not Reject.
    pub(super) fn read(
        density: Density,
        require_density: bool,
        ambiguity: f64,
        document_size: usize,
        parse_time: Duration,
    ) -> Self {
        let tier = density.tier();
        let valid = tier != QualityTier::Reject || !require_density;
        let error = (!valid).then(|| {
            AispError::validation_error(format!(
                "Semantic density δ={:.2} is below {}, the least a document may have",
                density.delta,
                crate::tier_thresholds::BRONZE
            ))
        });
        Self {
            valid,
            tier,
            tier_symbol: tier.symbol().to_string(),
            tier_name: tier.name().to_string(),
            tier_value: tier.value(),
            delta: density.delta,
            pure_density: density.pure_density,
            ambiguity,
            mode: "rust-pure".to_string(),
            document_size,
            parse_time: Some(parse_time),
            total_time: None,
            ast: None,
            rule_verification: None,
            parse_errors: Vec::new(),
            warnings: Vec::new(),
            error,
        }
    }

    /// Mark an analysed document as invalid, keeping its analysis for reporting.
    pub(super) fn reject(&mut self, error: AispError) {
        self.valid = false;
        self.tier = QualityTier::Reject;
        self.tier_symbol = "⊘".to_string();
        self.tier_name = "Reject".to_string();
        self.tier_value = 0;
        self.error = Some(error);
    }

    /// Check if document has acceptable quality
    pub fn is_acceptable(&self) -> bool {
        self.valid && self.tier != QualityTier::Reject && self.ambiguity < 0.02
    }

    /// Get detailed error message
    pub fn error_message(&self) -> Option<String> {
        self.error.as_ref().map(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_validation_config_default() {
        let config = ValidationConfig::default();
        assert_eq!(config.max_document_size, MAX_DOCUMENT_SIZE);
        assert!(!config.strict_mode);
        assert!(config.strict_formal_verification);
    }

    #[test]
    fn test_validation_result_failed() {
        let error = AispError::validation_error("Test error");
        let result = ValidationResult::failed(error, 1000);

        assert!(!result.valid);
        assert_eq!(result.tier, QualityTier::Reject);
        assert_eq!(result.document_size, 1000);
        assert!(result.error.is_some());
    }

    #[test]
    fn test_validation_result_acceptable() {
        let error = AispError::validation_error("Test error");
        let mut result = ValidationResult::failed(error, 1000);

        // Should not be acceptable when failed
        assert!(!result.is_acceptable());

        // Make it acceptable
        result.valid = true;
        result.tier = QualityTier::Gold;
        result.ambiguity = 0.01;
        assert!(result.is_acceptable());

        // High ambiguity should make it unacceptable
        result.ambiguity = 0.05;
        assert!(!result.is_acceptable());
    }

    #[test]
    fn test_validation_config_clone() {
        let config1 = ValidationConfig::default();
        let config2 = config1.clone();
        assert_eq!(config1.max_document_size, config2.max_document_size);
        assert_eq!(config1.strict_mode, config2.strict_mode);
    }
}
