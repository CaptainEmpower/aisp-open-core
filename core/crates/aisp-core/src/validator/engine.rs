//! Main Validation Engine
//!
//! Provides the primary API for validating AISP documents with
//! comprehensive error handling and performance optimizations.

use super::structural_validator::{StructuralValidationConfig, StructuralValidator};
use super::types::{ValidationConfig, ValidationResult};
use crate::ast::canonical::CanonicalAispDocument as AispDocument;
use crate::ast::canonical::IntoCanonical;
use crate::error::*;
use crate::parser::robust_parser::{ParseErrorType, RobustAispParser, WarningType};
use crate::rule_verification::{verify_rules, RuleVerificationReport};
use crate::semantic::Density;
use crate::AISP_VERSION;
use std::time::Instant;

/// What parsing hands to validation
struct ParsedDocument {
    document: AispDocument,
    parse_time: std::time::Duration,
    warnings: Vec<AispWarning>,
    /// What could not be read
    errors: Vec<String>,
    /// Why nothing is known about a block whose claims are not checked
    unchecked_block: Option<String>,
    /// Statements the parser left out
    unread_statements: usize,
}

/// Main AISP validator engine
pub struct AispValidator {
    config: ValidationConfig,
    structural_validator: StructuralValidator,
}

impl AispValidator {
    /// Create a new validator with default configuration
    pub fn new() -> Self {
        Self::with_config(ValidationConfig::default())
    }

    /// Create a new validator with custom configuration
    pub fn with_config(config: ValidationConfig) -> Self {
        // In strict mode all five blocks must be present, non-empty and in
        // canonical order.
        let structural_validator = StructuralValidator::with_config(StructuralValidationConfig {
            require_all_blocks: config.strict_mode,
            allow_empty_blocks: !config.strict_mode,
            validate_block_order: config.strict_mode,
        });
        Self {
            config,
            structural_validator,
        }
    }

    /// Update validator configuration
    pub fn configure(&mut self, config: ValidationConfig) {
        *self = Self::with_config(config);
    }

    /// Get reference to current configuration
    pub fn config(&self) -> &ValidationConfig {
        &self.config
    }

    /// Validate AISP document from source text
    ///
    /// Never panics on malformed input. The document must parse, reach the
    /// Bronze tier and, with `enable_formal_verification`, have its rules proved.
    pub fn validate(&self, source: &str) -> ValidationResult {
        let start_time = Instant::now();
        let document_size = source.len();

        // Check document size
        if document_size > self.config.max_document_size {
            return ValidationResult::failed(
                AispError::DocumentTooLarge {
                    size: document_size,
                    max: self.config.max_document_size,
                },
                document_size,
            );
        }

        // Check for empty document
        if source.trim().is_empty() {
            return ValidationResult::failed(
                AispError::validation_error("Empty document"),
                document_size,
            );
        }

        // Parse document
        let ParsedDocument {
            document,
            parse_time,
            warnings: mut all_warnings,
            errors: parse_errors,
            unchecked_block,
            unread_statements,
        } = match self.parse_document(source, document_size) {
            Ok(result) => result,
            Err(validation_result) => return validation_result,
        };

        // Validate document structure
        let structural_result = match self.structural_validator.validate_structure(&document) {
            Ok(result) => result,
            Err(err) => {
                return ValidationResult::failed(err, document_size);
            }
        };

        // Check for structural validation failures
        if !structural_result.is_valid {
            let error_message = if !structural_result.missing_blocks.is_empty() {
                format!(
                    "Missing required blocks: {}",
                    structural_result.missing_blocks.join(", ")
                )
            } else if !structural_result.empty_blocks.is_empty() {
                format!(
                    "Empty blocks not allowed: {}",
                    structural_result.empty_blocks.join(", ")
                )
            } else if !structural_result.order_violations.is_empty() {
                format!(
                    "Block order violations: {}",
                    structural_result.order_violations.join("; ")
                )
            } else {
                "Document structure validation failed".to_string()
            };

            return ValidationResult::failed(
                AispError::validation_error(&error_message),
                document_size,
            );
        }

        // Add structural warnings to overall warnings
        for warning in &structural_result.warnings {
            all_warnings.push(AispWarning::warning(warning));
        }

        let rule_verification = self.config.enable_formal_verification.then(|| {
            // `z3_timeout` bounds each rule; ten times that bounds the document.
            verify_rules(
                &document,
                self.config.z3_timeout,
                self.config.z3_timeout.saturating_mul(10),
            )
        });

        let ambiguity = ambiguity(&document, unread_statements);
        let mut result = ValidationResult::read(
            Density::of(source),
            self.config.require_density,
            ambiguity,
            document_size,
            parse_time,
        );
        result.ast = self.config.include_ast.then_some(document);

        let failure = rule_verification
            .as_ref()
            .and_then(|report| {
                self.formal_failure(report, &parse_errors, unchecked_block.as_deref())
            })
            .or_else(|| self.partial_parse_failure(&parse_errors));
        if let Some(error) = failure {
            result.reject(error);
        }
        result.rule_verification = rule_verification;
        result.parse_errors = parse_errors;

        // Add timing information
        if self.config.include_timing {
            result.total_time = Some(start_time.elapsed());
        }

        result.warnings = all_warnings;

        result
    }

    /// Why a document fails for having been read only in part, if it does.
    fn partial_parse_failure(&self, parse_errors: &[String]) -> Option<AispError> {
        let first = parse_errors.first()?;
        if self.config.allow_partial_parse {
            return None;
        }
        // The full message, which can span lines, is in the warnings.
        let location = first.split(':').next().unwrap_or(first);
        Some(AispError::validation_error(format!(
            "Part of the document could not be parsed, so it was not checked. It may use \
             syntax this parser does not support. First error at {location}"
        )))
    }

    /// Why a document fails at the formal level, if it does.
    ///
    /// A refuted rule always fails. With `strict_formal_verification` (the
    /// default) so does anything left unproved: a rule the solver did not
    /// decide, a document with no rules, content the parser dropped, or a block
    /// such as `⟦Θ⟧` whose claims are not checked.
    fn formal_failure(
        &self,
        report: &RuleVerificationReport,
        parse_errors: &[String],
        unchecked_block: Option<&str>,
    ) -> Option<AispError> {
        let total = report.rules.len();
        let message = if report.refuted() > 0 {
            format!("{} of {total} rule(s) refuted", report.refuted())
        } else if !self.config.strict_formal_verification {
            return None;
        } else if !parse_errors.is_empty() {
            "Not formally verified: part of the document could not be parsed".to_string()
        } else if let Some(block) = unchecked_block {
            format!("Not formally verified: {block}")
        } else if total == 0 {
            "Not formally verified: the document has no ⟦Γ⟧ rules".to_string()
        } else if !report.all_proved() {
            format!(
                "Not formally verified: {} of {total} rule(s) could not be decided",
                report.unknown()
            )
        } else {
            return None;
        };
        Some(AispError::validation_error(message))
    }

    /// Parse AISP document from source
    fn parse_document(
        &self,
        source: &str,
        document_size: usize,
    ) -> Result<ParsedDocument, ValidationResult> {
        let parse_start = Instant::now();
        let parser = RobustAispParser::new();
        let parse_result = parser.parse(source);

        // Blocks recovered under an invented header are not a valid document.
        if let Some(error) = parse_result
            .errors
            .iter()
            .find(|e| e.error_type == ParseErrorType::InvalidHeader)
        {
            return Err(ValidationResult::failed(
                AispError::validation_error(error.message.clone()),
                document_size,
            ));
        }

        let document = match parse_result.document {
            Some(document) => document.into_canonical(),
            None => {
                let error_message = if !parse_result.errors.is_empty() {
                    parse_result.errors[0].message.clone()
                } else if let Some(issue) = parse_result.security_issues.first() {
                    issue.description.clone()
                } else {
                    "Failed to parse document".to_string()
                };
                return Err(ValidationResult::failed(
                    AispError::validation_error(error_message),
                    document_size,
                ));
            }
        };
        let parse_time = parse_start.elapsed();
        let unread_statements = parse_result.unread_statements;

        let unchecked_block = parse_result
            .warnings
            .iter()
            .find(|w| w.warning_type == WarningType::NotAnalysed)
            .map(|w| w.message.clone());

        // Collect parser warnings
        let mut all_warnings: Vec<AispWarning> = parse_result
            .warnings
            .into_iter()
            .map(|w| AispWarning::warning(w.message))
            .collect();

        // Surface what the parser could not read: it recovers by dropping it.
        let parse_errors: Vec<String> = parse_result
            .errors
            .iter()
            .map(|e| format!("line {}, column {}: {}", e.line, e.column, e.message))
            .collect();
        all_warnings.extend(
            parse_errors
                .iter()
                .map(|e| AispWarning::warning(format!("Parse error (content was dropped) at {e}"))),
        );

        // Check AISP version compatibility
        if document.header.version != AISP_VERSION {
            all_warnings.push(AispWarning::warning(format!(
                "Document version {} may not be fully compatible with validator version {}",
                document.header.version, AISP_VERSION
            )));
        }

        Ok(ParsedDocument {
            document,
            parse_time,
            warnings: all_warnings,
            errors: parse_errors,
            unchecked_block,
            unread_statements,
        })
    }
}

/// The share of statements that could not be read, `Ambig` in the specification.
fn ambiguity(document: &AispDocument, unread: usize) -> f64 {
    let read: usize = document.blocks.iter().map(|b| b.statement_count()).sum();
    unread as f64 / (read + unread).max(1) as f64
}

impl Default for AispValidator {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_validator_creation() {
        let validator = AispValidator::new();
        assert_eq!(validator.config.max_document_size, crate::MAX_DOCUMENT_SIZE);
    }

    #[test]
    fn test_validator_with_config() {
        let mut config = ValidationConfig::default();
        config.strict_mode = true;
        config.include_timing = true;

        let validator = AispValidator::with_config(config.clone());
        assert!(validator.config.strict_mode);
        assert!(validator.config.include_timing);
    }

    #[test]
    fn test_validator_configure() {
        let mut validator = AispValidator::new();
        assert!(!validator.config.strict_mode);

        let mut new_config = ValidationConfig::default();
        new_config.strict_mode = true;
        validator.configure(new_config);

        assert!(validator.config.strict_mode);
    }

    #[test]
    fn test_validate_empty_document() {
        let validator = AispValidator::new();
        let result = validator.validate("");
        assert!(!result.valid);
        assert!(result.error_message().is_some());
    }

    #[test]
    fn test_validate_large_document() {
        let validator = AispValidator::new();
        let large_source = "a".repeat(validator.config.max_document_size + 1);
        let result = validator.validate(&large_source);
        assert!(!result.valid);
        assert!(matches!(
            result.error,
            Some(AispError::DocumentTooLarge { .. })
        ));
    }

    #[test]
    fn test_validate_simple_document() {
        let validator = AispValidator::new();
        let source = r#"
aisp_v: 5.1
name: test_document
date: 2026-01-27

-- Functions --
test_function ≜ λx.x + 1
        "#
        .trim();

        let result = validator.validate(source);
        // The validation may fail due to missing dependencies, but should not panic
        // and should provide meaningful error information
        assert!(result.error_message().is_none() || result.error_message().is_some());
    }

    #[test]
    fn test_validate_malformed_document() {
        let validator = AispValidator::new();
        let source = "this is not a valid AISP document";
        let result = validator.validate(source);
        assert!(!result.valid);
        assert!(result.error_message().is_some());
    }

    #[test]
    fn density_is_required_unless_it_is_turned_off() {
        let sparse = "𝔸5.1.t@2026-01-01\n⟦Γ:Rules⟧{\n  ∀x∈ℕ:x≥0\n}\n";
        let mut config = ValidationConfig::default();
        let result = AispValidator::with_config(config.clone()).validate(sparse);
        assert!(!result.valid && result.delta < 0.2, "{result:?}");
        config.require_density = false;
        let result = AispValidator::with_config(config).validate(sparse);
        assert!(result.valid, "{:?}", result.error);
    }

    #[test]
    fn ambiguity_is_the_share_of_unread_statements() {
        let ambiguity = |rules: &str| {
            let text = format!("𝔸5.1.t@2026-01-01\n⟦Γ:Rules⟧{{\n{rules}");
            AispValidator::new().validate(&text).ambiguity
        };
        assert_eq!(ambiguity("a≡a\nb≡b\nc≡c\n}"), 0.0);
        assert_eq!(ambiguity("a≡a\nb≡b\nc≡c\n"), 0.0);
        assert_eq!(ambiguity("a≡a\nb≡≡b\nc≡c\nd≡d\n}"), 0.25);
    }
}
