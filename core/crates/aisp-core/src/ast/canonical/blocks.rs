//! Canonical AST Block Definitions
//!
//! Focused module containing block structure definitions, operations,
//! and parsing logic following SRP architecture.

use super::types::*;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Canonical Block representation with consistent method access patterns
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum CanonicalAispBlock {
    Meta(MetaBlock),
    Types(TypesBlock),
    Rules(RulesBlock),
    Functions(FunctionsBlock),
    Evidence(EvidenceBlock),
}

impl CanonicalAispBlock {
    /// Get block type name - CANONICAL method access pattern
    pub fn block_type(&self) -> &'static str {
        match self {
            CanonicalAispBlock::Meta(_) => "Meta",
            CanonicalAispBlock::Types(_) => "Types",
            CanonicalAispBlock::Rules(_) => "Rules",
            CanonicalAispBlock::Functions(_) => "Functions",
            CanonicalAispBlock::Evidence(_) => "Evidence",
        }
    }

    /// Number of statements read from the source
    pub fn statement_count(&self) -> usize {
        match self {
            CanonicalAispBlock::Meta(b) => b.raw_entries.len(),
            CanonicalAispBlock::Types(b) => b.raw_definitions.len(),
            CanonicalAispBlock::Rules(b) => b.raw_rules.len(),
            CanonicalAispBlock::Functions(b) => b.raw_functions.len(),
            CanonicalAispBlock::Evidence(b) => b.raw_evidence.len(),
        }
    }

    /// Get block as meta block if applicable
    pub fn as_meta(&self) -> Option<&MetaBlock> {
        match self {
            CanonicalAispBlock::Meta(meta) => Some(meta),
            _ => None,
        }
    }

    /// Get block as types block if applicable
    pub fn as_types(&self) -> Option<&TypesBlock> {
        match self {
            CanonicalAispBlock::Types(types) => Some(types),
            _ => None,
        }
    }

    /// Get block as rules block if applicable
    pub fn as_rules(&self) -> Option<&RulesBlock> {
        match self {
            CanonicalAispBlock::Rules(rules) => Some(rules),
            _ => None,
        }
    }

    /// Get block as functions block if applicable
    pub fn as_functions(&self) -> Option<&FunctionsBlock> {
        match self {
            CanonicalAispBlock::Functions(functions) => Some(functions),
            _ => None,
        }
    }

    /// Get block as evidence block if applicable
    pub fn as_evidence(&self) -> Option<&EvidenceBlock> {
        match self {
            CanonicalAispBlock::Evidence(evidence) => Some(evidence),
            _ => None,
        }
    }
}

/// Meta block for document metadata and configuration
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MetaBlock {
    pub entries: HashMap<String, MetaEntry>,
    pub raw_entries: Vec<String>,
    pub span: Option<Span>,
}

/// Types block for type definitions
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TypesBlock {
    pub definitions: HashMap<String, TypeDefinition>,
    pub raw_definitions: Vec<String>,
    pub span: Option<Span>,
}

/// Rules block for logical rules and constraints
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RulesBlock {
    pub rules: Vec<LogicalRule>,
    pub raw_rules: Vec<String>,
    pub span: Option<Span>,
}

/// Functions block for function definitions
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FunctionsBlock {
    pub functions: Vec<FunctionDefinition>,
    pub raw_functions: Vec<String>,
    pub span: Option<Span>,
}

/// Evidence block for validation evidence
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EvidenceBlock {
    pub delta: Option<f64>,
    pub phi: Option<u64>,
    pub tau: Option<String>,
    pub metrics: HashMap<String, f64>,
    pub raw_evidence: Vec<String>,
    pub span: Option<Span>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_block_type_identification() {
        let meta_block = CanonicalAispBlock::Meta(MetaBlock {
            entries: HashMap::new(),
            raw_entries: vec!["test".to_string()],
            span: None,
        });

        assert_eq!(meta_block.block_type(), "Meta");
        assert!(meta_block.as_meta().is_some());
        assert!(meta_block.as_types().is_none());
    }

    #[test]
    fn test_block_accessor_methods() {
        let types_block = CanonicalAispBlock::Types(TypesBlock {
            definitions: HashMap::new(),
            raw_definitions: Vec::new(),
            span: None,
        });

        assert!(types_block.as_types().is_some());
        assert!(types_block.as_meta().is_none());
        assert!(types_block.as_rules().is_none());
        assert!(types_block.as_functions().is_none());
        assert!(types_block.as_evidence().is_none());
    }
}
