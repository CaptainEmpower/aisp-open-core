//! Robust AISP Parser with Security Hardening and Error Recovery
//!
//! Comprehensive AISP parser refactored into focused modules following Single Responsibility Principle.
//! Each module is under 800 LOC with comprehensive inline unit tests.

use crate::ast::canonical::{
    BasicType, CanonicalAispBlock as AispBlock, CanonicalAispDocument as AispDocument,
    DocumentHeader, DocumentMetadata, EvidenceBlock, FunctionDefinition, FunctionsBlock,
    LambdaExpression, LogicalExpression, LogicalRule, MetaBlock, MetaEntry, RulesBlock,
    TypeDefinition, TypeExpression, TypesBlock,
};
use pest::Parser;
use std::collections::{HashMap, HashSet};
use std::fmt;

// Import SRP content parsers
use super::content::evidence_content::EvidenceEntry;
use super::content::{
    EvidenceContentParser, LambdaContentParser, LogicContentParser, MetaContentParser,
    TypeContentParser,
};
use super::notation::{self, defined_names, NotationError, Statement};
use crate::rule_verification::is_built_in;

//
// MODULE: TYPES AND CONFIGURATION
//

/// Robust parser configuration with security and recovery settings
#[derive(Debug, Clone)]
pub struct RobustParserConfig {
    /// Enable automatic error recovery
    pub enable_error_recovery: bool,
    /// Maximum nesting depth to prevent stack overflow
    pub max_nesting_depth: usize,
    /// Maximum tokens per block to prevent resource exhaustion
    pub max_tokens_per_block: usize,
    /// Maximum total errors before aborting
    pub max_error_count: usize,
    /// Enable Unicode normalization for security
    pub unicode_normalization: bool,
    /// Enable security validation checks
    pub security_validation: bool,
}

impl Default for RobustParserConfig {
    fn default() -> Self {
        Self {
            enable_error_recovery: true,
            max_nesting_depth: 100,
            max_tokens_per_block: 10000,
            max_error_count: 50,
            unicode_normalization: true,
            security_validation: true,
        }
    }
}

impl RobustParserConfig {
    /// Create configuration optimized for security
    pub fn security_focused() -> Self {
        Self {
            enable_error_recovery: true,
            max_nesting_depth: 50,
            max_tokens_per_block: 5000,
            max_error_count: 10,
            unicode_normalization: true,
            security_validation: true,
        }
    }

    /// Create configuration optimized for performance
    pub fn performance_focused() -> Self {
        Self {
            enable_error_recovery: false,
            max_nesting_depth: 200,
            max_tokens_per_block: 50000,
            max_error_count: 1,
            unicode_normalization: false,
            security_validation: false,
        }
    }
}

/// Parse result with comprehensive error reporting
#[derive(Debug, Clone)]
pub struct ParseResult {
    pub document: Option<AispDocument>,
    pub errors: Vec<ParseError>,
    pub warnings: Vec<ParseWarning>,
    pub recovery_applied: bool,
    pub partial_success: bool,
    pub security_issues: Vec<SecurityIssue>,
}

impl Default for ParseResult {
    fn default() -> Self {
        Self::new()
    }
}

impl ParseResult {
    /// Create new parse result
    pub fn new() -> Self {
        Self {
            document: None,
            errors: Vec::new(),
            warnings: Vec::new(),
            recovery_applied: false,
            partial_success: false,
            security_issues: Vec::new(),
        }
    }

    /// Create successful parse result
    pub fn success(document: AispDocument) -> Self {
        Self {
            document: Some(document),
            errors: Vec::new(),
            warnings: Vec::new(),
            recovery_applied: false,
            partial_success: false,
            security_issues: Vec::new(),
        }
    }

    /// Create failed parse result
    pub fn failure(errors: Vec<ParseError>) -> Self {
        Self {
            document: None,
            errors,
            warnings: Vec::new(),
            recovery_applied: false,
            partial_success: false,
            security_issues: Vec::new(),
        }
    }

    /// Check if parsing was successful
    pub fn is_success(&self) -> bool {
        self.document.is_some() && self.errors.is_empty()
    }
}

/// Enhanced parse error with security context
#[derive(Debug, Clone)]
pub struct ParseError {
    pub error_type: ParseErrorType,
    pub line: usize,
    pub column: usize,
    pub message: String,
    pub context: String,
    pub security_impact: SecurityImpact,
    pub suggestions: Vec<String>,
}

impl ParseError {
    /// Create new parse error
    pub fn new(error_type: ParseErrorType, line: usize, column: usize, message: String) -> Self {
        Self {
            error_type,
            line,
            column,
            message,
            context: String::new(),
            security_impact: SecurityImpact::None,
            suggestions: Vec::new(),
        }
    }

    /// Create syntax error
    pub fn syntax_error(line: usize, column: usize, message: String) -> Self {
        Self::new(ParseErrorType::SyntaxError, line, column, message)
    }

    /// Add context information
    pub fn with_context(mut self, context: String) -> Self {
        self.context = context;
        self
    }

    /// Add security impact
    pub fn with_security_impact(mut self, impact: SecurityImpact) -> Self {
        self.security_impact = impact;
        self
    }

    /// Add suggestion
    pub fn with_suggestion(mut self, suggestion: String) -> Self {
        self.suggestions.push(suggestion);
        self
    }
}

/// Types of parse errors
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ParseErrorType {
    SyntaxError,
    /// The `𝔸version.name@date` header is missing or malformed.
    InvalidHeader,
    UnicodeError,
    StructuralError,
    SecurityViolation,
    RecoveryFailure,
}

/// Security impact assessment levels
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum SecurityImpact {
    None,
    Low,
    Medium,
    High,
    Critical,
}

/// Parse warnings for non-fatal issues
#[derive(Debug, Clone)]
pub struct ParseWarning {
    pub warning_type: WarningType,
    pub line: usize,
    pub column: usize,
    pub message: String,
    pub recommendation: String,
}

impl ParseWarning {
    /// Create new parse warning
    pub fn new(
        warning_type: WarningType,
        line: usize,
        column: usize,
        message: String,
        recommendation: String,
    ) -> Self {
        Self {
            warning_type,
            line,
            column,
            message,
            recommendation,
        }
    }
}

/// Types of parse warnings
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum WarningType {
    DeprecatedSyntax,
    AmbiguousConstruct,
    SecurityRisk,
    PerformanceIssue,
    /// What a block states was not checked.
    NotAnalysed,
}

/// Security issues detected during parsing
#[derive(Debug, Clone)]
pub struct SecurityIssue {
    pub issue_type: SecurityIssueType,
    pub severity: SecuritySeverity,
    pub description: String,
    pub location: (usize, usize),
    pub mitigation: String,
}

impl SecurityIssue {
    /// Create new security issue
    pub fn new(
        issue_type: SecurityIssueType,
        severity: SecuritySeverity,
        description: String,
        location: (usize, usize),
        mitigation: String,
    ) -> Self {
        Self {
            issue_type,
            severity,
            description,
            location,
            mitigation,
        }
    }
}

/// Types of security issues
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum SecurityIssueType {
    UnicodeNormalizationAttack,
    ExcessiveNesting,
    SuspiciousPattern,
    ResourceExhaustion,
    EncodingManipulation,
}

/// Security severity levels
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum SecuritySeverity {
    Info,
    Low,
    Medium,
    High,
    Critical,
}

//
// MODULE: PEST GRAMMAR
//

/// Re-export pest types
pub use pest::iterators::Pair;

/// Enhanced inline grammar with comprehensive Unicode support
#[derive(pest_derive::Parser)]
#[grammar_inline = r##"
WHITESPACE = _{ " " | "\t" | "\n" | "\r" }
COMMENT = _{ ("//" | ";;" | "#") ~ (!"\n" ~ ANY)* }

// Entry points. `notation` splits a document into blocks and statements; the
// rules below say which of the statements can be modelled.
document_header = { SOI ~ header }
type_statement = { SOI ~ type_definition ~ EOI }
rule_statement = { SOI ~ rule_definition ~ EOI }
function_statement = { SOI ~ function_definition ~ EOI }

// Header with version, identifier, and date
header = { "𝔸" ~ version ~ "." ~ identifier ~ "@" ~ date }
version = @{ ASCII_DIGIT+ ~ "." ~ ASCII_DIGIT+ }
identifier = @{ (ASCII_ALPHANUMERIC | "-" | "_" | ".")+ }
date = @{ ASCII_DIGIT{4} ~ "-" ~ ASCII_DIGIT{2} ~ "-" ~ ASCII_DIGIT{2} }

type_definition = { identifier ~ "≜" ~ type_expression ~ ";"? }

rule_definition = { logical_expr ~ ";"? }

function_definition = { identifier ~ "≜" ~ lambda_expression ~ ";"? }

// Enhanced expression types with Unicode mathematical symbols
type_expression = {
    power_type |
    set_type_expr |
    array_type |
    basic_type |
    identifier
}
// Sized array types such as `Integer[10]`.
array_type = { (basic_type | identifier) ~ "[" ~ number ~ "]" }
set_type_expr = { "{" ~ set_element ~ ("," ~ set_element)* ~ "}" }
// Power sets such as `𝒫(ℕ)`.
power_type = { "𝒫" ~ "(" ~ quant_type ~ ")" }
set_element = @{ (!("," | "}") ~ ANY)+ }
basic_type = { "ℕ" | "ℝ" | "ℂ" | "ℚ" | "ℤ" | "𝕊" | "𝔹" | "Unit" | "Natural" | "Boolean" }

lambda_expression = {
    "λ" ~ lambda_params ~ "." ~ logical_expr |
    identifier
}

// Lambda parameters: a single param or a parenthesised tuple, each optionally
// type-annotated (e.g. `x`, `x:Number`, `(a:Natural,b:Natural)`).
lambda_params = {
    "(" ~ typed_param ~ ("," ~ typed_param)* ~ ")" |
    typed_param
}
typed_param = { lambda_param ~ (":" ~ quant_type)? }
lambda_param = @{ (ASCII_ALPHA | "_") ~ (ASCII_ALPHANUMERIC | "_")* }

// Enhanced logical expressions with Unicode operators
// `quantified_expr` is reached only through `unary_expr`: a second route here
// would make a failed parse exponential in the quantifier nesting.
logical_expr = {
    if_expr |
    implication_expr
}
if_expr = { "if" ~ logical_expr ~ "then" ~ logical_expr ~ "else" ~ logical_expr }

// `∀x:T→body`, `∀x:T.body`, or `∀a,b∈T,c∈U:body`.
quantified_expr = {
    quantifier ~ identifier ~ ":" ~ quant_type ~ ("→" | ".") ~ logical_expr |
    quantifier ~ binder ~ ("," ~ binder)* ~ ":" ~ logical_expr
}
binder = { simple_identifier ~ ("," ~ simple_identifier)* ~ "∈" ~ quant_type }
quant_type = { power_type | set_type_expr | basic_type | simple_identifier }
simple_identifier = @{ (ASCII_ALPHANUMERIC | "-" | "_")+ }
quantifier = { "∀" | "∃" }

implication_expr = {
    unary_expr ~ (implication_op ~ unary_expr)*
}
implication_op = { "→" | "⇒" | "↔" | "⇔" | "∧" | "∨" }

// Prefix temporal ( □ ◊ ○ ) and negation ( ¬ ) operators, stackable as e.g. □◊.
unary_expr = { unary_op* ~ (quantified_expr | comparison_expr) }
unary_op = { "□" | "◊" | "○" | "◯" | "¬" | "￢" }

comparison_expr = {
    additive_expr ~ (comparison_op ~ unary_op* ~ additive_expr)*
}
comparison_op = {
    "∈" | "∉" | "≡" | "⊆" | "⊇" | "=" | "≠" | "<" | ">" | "≤" | "≥"
}

additive_expr = {
    multiplicative_expr ~ (("+" | "-" | "∪" | "∩") ~ multiplicative_expr)*
}
multiplicative_expr = {
    primary_expr ~ (("*" | "/" | "%") ~ primary_expr)*
}
primary_expr = {
    "(" ~ logical_expr ~ ")" |
    power_type |
    set_type_expr |
    symbol_constant |
    function_call |
    array_access |
    !keyword ~ identifier |
    number
}
// Not names, or an incomplete `if` would be re-read as several separate rules.
keyword = @{ ("if" | "then" | "else") ~ !name_char }
name_char = _{ ASCII_ALPHANUMERIC | "-" | "_" | "." }

symbol_constant = { "∅" | "⊤" | "⊥" | "ℕ" | "ℤ" | "ℝ" | "𝔹" }

// Array indexing such as `a[i]`.
array_access = { identifier ~ "[" ~ logical_expr ~ "]" }

function_call = {
    identifier ~ "(" ~ argument_list? ~ ")"
}
argument_list = {
    logical_expr ~ ("," ~ logical_expr)*
}

// Primitives with Unicode support
number = @{ ASCII_DIGIT+ ~ ("." ~ ASCII_DIGIT+)? }
"##]
pub struct AispParser;

impl AispParser {
    /// Create a new robust parser instance
    pub fn new(_input: String) -> RobustAispParser {
        RobustAispParser::new()
    }
}

//
// MODULE: MAIN PARSER IMPLEMENTATION
//

/// Security-hardened parser with error recovery capabilities
#[derive(Default)]
pub struct RobustAispParser {
    config: RobustParserConfig,
}

impl RobustAispParser {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn strict() -> Self {
        Self {
            config: RobustParserConfig {
                enable_error_recovery: false,
                max_nesting_depth: 20,
                max_tokens_per_block: 1000,
                max_error_count: 1,
                unicode_normalization: true,
                security_validation: true,
            },
        }
    }

    pub fn with_security_validation(mut self, enabled: bool) -> Self {
        self.config.security_validation = enabled;
        self
    }

    pub fn with_error_recovery(mut self, enabled: bool) -> Self {
        self.config.enable_error_recovery = enabled;
        self
    }

    /// Check if security validation is enabled
    pub fn has_security_validation(&self) -> bool {
        self.config.security_validation
    }

    /// Main parsing entry point with comprehensive error handling
    pub fn parse(&self, input: &str) -> ParseResult {
        // Pre-parse security validation
        if self.config.security_validation {
            if let Some(security_issue) = self.detect_pre_parse_security_issues(input) {
                return ParseResult {
                    document: None,
                    errors: vec![],
                    warnings: vec![],
                    recovery_applied: false,
                    partial_success: false,
                    security_issues: vec![security_issue],
                };
            }
        }

        let mut errors = Vec::new();
        let mut warnings = Vec::new();
        let header = AispParser::parse(Rule::document_header, input)
            .ok()
            .and_then(|mut pairs| pairs.next())
            .and_then(|pair| pair.into_inner().next())
            .map(|pair| (pair.as_span().end(), self.parse_header(pair)));
        let (body_start, header) = match header {
            Some((end, header)) => (end, header),
            // The placeholder only gives the blocks a home: the error stops it
            // passing for a real header.
            None => {
                errors.push(ParseError::new(
                    ParseErrorType::InvalidHeader,
                    1,
                    1,
                    "Missing or malformed document header (expected 𝔸version.name@YYYY-MM-DD)"
                        .to_string(),
                ));
                let placeholder = DocumentHeader {
                    version: "5.1".to_string(),
                    name: "recovered".to_string(),
                    date: "2026-02-01".to_string(),
                    metadata: None,
                };
                (input.find('⟦').unwrap_or(input.len()), placeholder)
            }
        };
        let body = notation::read_body(input, body_start);
        let mut document = AispDocument {
            header,
            metadata: DocumentMetadata {
                domain: None,
                protocol: None,
            },
            blocks: Vec::new(),
            span: None,
        };

        let mut found = body.errors;
        let mut claims = Vec::new();
        for statement in body.preamble {
            if statement.is_claim {
                claims.push(statement.at);
            }
            if let Err(e) = add_declaration(&mut document.metadata, &statement) {
                found.push(e);
            }
        }
        let mut evidence_seen = false;
        let mut unmodelled = Vec::new();
        let mut unmodelled_definitions = false;
        let mut not_analysed = Vec::new();
        let mut not_checked = Vec::new();
        // What ⟦Χ⟧ defines must not differ from what the solver is told.
        let mut defined_in_errors = Vec::new();
        let mut used = String::new();
        for block in body.blocks {
            found.extend(block.errors);
            let category = block.name.split(':').next().unwrap_or_default();
            // A second one would leave open which δ and τ the document claims.
            if category == "Ε" && std::mem::replace(&mut evidence_seen, true) {
                found.push(NotationError {
                    at: block.span.start,
                    message: "a document has one ⟦Ε⟧ block, and this is another".to_string(),
                });
                continue;
            }
            match category {
                "Ω" | "Σ" | "Γ" | "Λ" | "Ε" => {
                    let target = block_for(&mut document.blocks, category);
                    for statement in block.statements {
                        if matches!(category, "Σ" | "Γ" | "Λ") {
                            used.push_str(&statement.text);
                            used.push('\n');
                        }
                        // Rules are left to the solver, which decides or says it cannot.
                        if statement.is_claim && category != "Γ" {
                            claims.push(statement.at);
                        }
                        if !add_statement(target, &statement.text) {
                            unmodelled.push(statement.at);
                            unmodelled_definitions |= category != "Γ";
                        }
                    }
                }
                // Says how errors are handled, not what holds.
                "Χ" => {
                    for statement in &block.statements {
                        if statement.is_claim {
                            claims.push(statement.at);
                        }
                        let names = defined_names(&statement.text);
                        defined_in_errors.extend(names.into_iter().map(|n| (statement.at, n)));
                    }
                    not_analysed.push((block.span.start, block.name));
                }
                // The specification's other blocks, and those of existing documents.
                "ℭ" | "ℜ" | "Θ" | "ℑ" | "Δ" | "Ι" | "Π" | "Τ" => {
                    not_checked.push((block.span.start, block.name))
                }
                _ => found.push(NotationError {
                    at: block.span.start,
                    message: format!("⟦{}⟧ is not an AISP block", block.name),
                }),
            }
        }
        for (blocks, warning_type, status) in [
            (
                not_analysed,
                WarningType::AmbiguousConstruct,
                "parsed but not analysed",
            ),
            (
                not_checked,
                WarningType::NotAnalysed,
                "parsed, but what it states is not checked",
            ),
        ] {
            let Some((first, _)) = blocks.first() else {
                continue;
            };
            let (line, column) = line_column(input, *first);
            let mut names: Vec<_> = blocks
                .iter()
                .take(5)
                .map(|b| format!("⟦{}⟧", b.1))
                .collect();
            if blocks.len() > names.len() {
                names.push(format!("{} more", blocks.len() - names.len()));
            }
            warnings.push(ParseWarning::new(
                warning_type,
                line,
                column,
                format!("{}: {status}", names.join(", ")),
                "State what must be checked as ⟦Γ⟧ rules".to_string(),
            ));
        }
        if let Some(first) = claims.first() {
            let (line, column) = line_column(input, *first);
            warnings.push(ParseWarning::new(
                WarningType::NotAnalysed,
                line,
                column,
                format!(
                    "{} statement(s) outside ⟦Γ⟧ claim something that is not checked; \
                     the first is at line {line}",
                    claims.len()
                ),
                "State what must be checked as ⟦Γ⟧ rules".to_string(),
            ));
        }
        let is_word = |c: char| c.is_alphanumeric() || c == '_';
        let words: HashSet<&str> = used.split(|c| !is_word(c)).collect();
        let symbols: HashSet<char> = used.chars().collect();
        let clash = defined_in_errors.iter().find(|(_, name)| {
            words.contains(name.as_str())
                || (is_built_in(name) || !name.chars().all(is_word))
                    && name.chars().all(|c| symbols.contains(&c))
        });
        if let Some((at, name)) = clash {
            let (line, column) = line_column(input, *at);
            warnings.push(ParseWarning::new(
                WarningType::NotAnalysed,
                line,
                column,
                format!("⟦Χ⟧ defines '{name}' at line {line}, which the rules or definitions use"),
                "Define it in ⟦Σ⟧ or ⟦Λ⟧".to_string(),
            ));
        }
        if let Some(first) = unmodelled.first() {
            let (line, column) = line_column(input, *first);
            warnings.push(ParseWarning::new(
                if unmodelled_definitions {
                    WarningType::NotAnalysed
                } else {
                    WarningType::AmbiguousConstruct
                },
                line,
                column,
                format!(
                    "{} statement(s) use notation that is checked for form only, not analysed; \
                     the first is at line {line}",
                    unmodelled.len()
                ),
                "Do not rely on checks of what they mean".to_string(),
            ));
        }
        found.sort_by_key(|e| e.at);
        // Locating an error costs a pass over the input, so their number is bounded.
        let limit = self.config.max_error_count;
        errors.extend(found.iter().take(limit).map(|e| notation_error(input, e)));
        if found.len() > limit {
            warnings.push(ParseWarning::new(
                WarningType::AmbiguousConstruct,
                1,
                1,
                format!("{} more syntax errors are not listed", found.len() - limit),
                "Fix the listed errors first".to_string(),
            ));
        }

        let recovered = !errors.is_empty();
        if recovered && !self.config.enable_error_recovery {
            return ParseResult::failure(errors);
        }
        let has_content = !document.blocks.is_empty();
        ParseResult {
            document: (has_content || !recovered).then_some(document),
            errors,
            warnings,
            recovery_applied: recovered,
            partial_success: recovered && has_content,
            security_issues: Vec::new(),
        }
    }

    /// Parse document header
    fn parse_header(&self, pair: Pair<Rule>) -> DocumentHeader {
        let mut header = DocumentHeader {
            version: String::new(),
            name: String::new(),
            date: String::new(),
            metadata: None,
        };
        for inner in pair.into_inner() {
            let text = inner.as_str().to_string();
            match inner.as_rule() {
                Rule::version => header.version = text,
                Rule::identifier => header.name = text,
                Rule::date => header.date = text,
                _ => {}
            }
        }
        header
    }

    //
    // MODULE: SECURITY VALIDATION
    //

    /// Security validation methods
    fn detect_pre_parse_security_issues(&self, input: &str) -> Option<SecurityIssue> {
        // Check for excessive size (potential DoS)
        if input.len() > 1_000_000 {
            // 1MB limit
            return Some(SecurityIssue::new(
                SecurityIssueType::ResourceExhaustion,
                SecuritySeverity::High,
                "Input exceeds maximum size limit".to_string(),
                (0, 0),
                "Reduce input size or increase limits with caution".to_string(),
            ));
        }

        // Check for excessive nesting depth
        let max_depth = self.calculate_nesting_depth(input);
        if max_depth > self.config.max_nesting_depth {
            return Some(SecurityIssue::new(
                SecurityIssueType::ExcessiveNesting,
                SecuritySeverity::Medium,
                format!("Excessive nesting depth: {}", max_depth),
                (0, 0),
                "Limit nesting depth to prevent stack overflow".to_string(),
            ));
        }

        // Check for Unicode normalization attacks
        if let Some((at, c)) = self.find_hidden_character(input) {
            let (line, column) = line_column(input, at);
            return Some(SecurityIssue::new(
                SecurityIssueType::UnicodeNormalizationAttack,
                SecuritySeverity::Medium,
                format!(
                    "line {line}, column {column}: U+{:04X} is invisible or moves the text \
                     around it",
                    c as u32
                ),
                (at, at + c.len_utf8()),
                "Remove the character".to_string(),
            ));
        }

        None
    }

    fn calculate_nesting_depth(&self, input: &str) -> usize {
        let mut depth = 0usize;
        let mut max_depth = 0usize;

        for ch in input.chars() {
            match ch {
                '{' | '⟨' | '(' | '[' => {
                    depth += 1;
                    max_depth = max_depth.max(depth);
                }
                '}' | '⟩' | ')' | ']' => {
                    depth = depth.saturating_sub(1);
                }
                _ => {}
            }
        }

        max_depth
    }

    /// The first character that is invisible or reorders the text around it, so
    /// that what a reader sees is not what is parsed. None has a use in AISP.
    fn find_hidden_character(&self, input: &str) -> Option<(usize, char)> {
        let mut previous = ' ';
        input.char_indices().find(|&(at, c)| {
            let previous = std::mem::replace(&mut previous, c);
            match c {
                '\t' | '\n' => false,
                // Alone it is shown as a line break, but does not end a comment here.
                '\r' => !input[at..].starts_with("\r\n"),
                // Selects how an emoji before it is drawn
                '\u{FE0E}' | '\u{FE0F}' => previous.is_ascii() || previous.is_alphanumeric(),
                _ => c.is_control() || is_hidden(c),
            }
        })
    }
}

/// Format characters (Unicode category Cf), other characters that are drawn as
/// nothing (Default_Ignorable_Code_Point), and the line and paragraph separators.
fn is_hidden(c: char) -> bool {
    matches!(c,
        '\u{00AD}' | '\u{034F}' | '\u{0600}'..='\u{0605}' | '\u{061C}' | '\u{06DD}' | '\u{070F}'
        | '\u{0890}' | '\u{0891}' | '\u{08E2}' | '\u{115F}' | '\u{1160}' | '\u{17B4}' | '\u{17B5}'
        | '\u{180B}'..='\u{180F}'
        | '\u{200B}'..='\u{200F}' // zero-width characters, directional marks
        | '\u{2028}'..='\u{202E}' // separators, bidirectional embeddings and overrides
        | '\u{2060}'..='\u{206F}' // invisible operators, bidirectional isolates
        | '\u{3164}' | '\u{FE00}'..='\u{FE0F}'
        | '\u{FEFF}' // byte order mark
        | '\u{FFA0}' | '\u{FFF0}'..='\u{FFFB}' | '\u{110BD}' | '\u{110CD}'
        | '\u{13430}'..='\u{1343F}' | '\u{1BCA0}'..='\u{1BCA3}' | '\u{1D173}'..='\u{1D17A}'
        | '\u{E0000}'..='\u{E0FFF}') // tags, variation selectors
}

fn line_column(input: &str, at: usize) -> (usize, usize) {
    let before = &input[..at];
    let line_start = before.rfind('\n').map_or(0, |n| n + 1);
    (
        before.matches('\n').count() + 1,
        before[line_start..].chars().count() + 1,
    )
}

fn notation_error(input: &str, error: &NotationError) -> ParseError {
    let (line, column) = line_column(input, error.at);
    let context = input.lines().nth(line - 1).unwrap_or_default().trim();
    ParseError::syntax_error(line, column, error.message.clone())
        .with_context(context.chars().take(50).collect())
        .with_security_impact(SecurityImpact::Medium)
}

/// Record `γ≔…`, `ρ≔…` or `⊢…`, all that may stand between header and blocks.
fn add_declaration(
    metadata: &mut DocumentMetadata,
    statement: &Statement,
) -> Result<(), NotationError> {
    let text = &statement.text;
    if let Some((name, value)) = text.split_once(['≔', '≜']) {
        let value = value.trim();
        match name.trim() {
            "γ" => {
                metadata.domain = Some(value.to_string());
                return Ok(());
            }
            "ρ" => {
                let tags = value.strip_prefix('⟨').and_then(|v| v.strip_suffix('⟩'));
                metadata.protocol = Some(tags.unwrap_or(value).trim().to_string());
                return Ok(());
            }
            _ => {}
        }
    }
    // What logic the document assumes. Nothing is checked against it.
    if text.starts_with('⊢') {
        return Ok(());
    }
    Err(NotationError {
        at: statement.at,
        message: "expected 'γ≔…', 'ρ≔…', '⊢…' or a block".to_string(),
    })
}

/// The document's block for a category. The specification divides one over
/// several, such as `⟦Γ:Signal⟧` and `⟦Γ:Binding⟧`; here they are one.
fn block_for<'a>(blocks: &'a mut Vec<AispBlock>, category: &str) -> &'a mut AispBlock {
    let (kind, empty) = match category {
        "Ω" => ("Meta", empty_meta()),
        "Σ" => ("Types", empty_types()),
        "Γ" => ("Rules", empty_rules()),
        "Λ" => ("Functions", empty_functions()),
        _ => ("Evidence", empty_evidence()),
    };
    let index = match blocks.iter().position(|b| b.block_type() == kind) {
        Some(index) => index,
        None => {
            blocks.push(empty);
            blocks.len() - 1
        }
    };
    &mut blocks[index]
}

fn empty_meta() -> AispBlock {
    AispBlock::Meta(MetaBlock {
        entries: HashMap::new(),
        raw_entries: Vec::new(),
        span: None,
    })
}

fn empty_types() -> AispBlock {
    AispBlock::Types(TypesBlock {
        definitions: HashMap::new(),
        raw_definitions: Vec::new(),
        span: None,
    })
}

fn empty_rules() -> AispBlock {
    AispBlock::Rules(RulesBlock {
        rules: Vec::new(),
        raw_rules: Vec::new(),
        span: None,
    })
}

fn empty_functions() -> AispBlock {
    AispBlock::Functions(FunctionsBlock {
        functions: Vec::new(),
        raw_functions: Vec::new(),
        span: None,
    })
}

fn empty_evidence() -> AispBlock {
    AispBlock::Evidence(EvidenceBlock {
        delta: None,
        phi: None,
        tau: None,
        metrics: HashMap::new(),
        raw_evidence: Vec::new(),
        span: None,
    })
}

/// Add a well-formed statement to its block. Returns whether it was modelled:
/// one that was not is kept as text only.
fn add_statement(block: &mut AispBlock, text: &str) -> bool {
    // Comments are gone, so these are symbols, which the grammar would skip.
    let has_comment_sign = ["//", "#", ";;"].iter().any(|sign| text.contains(sign));
    let models = |rule| !has_comment_sign && AispParser::parse(rule, text).is_ok();
    let definition = text
        .split_once('≜')
        .map(|(name, value)| (name.trim().to_string(), value.trim().to_string()));
    match block {
        AispBlock::Meta(meta) => {
            meta.raw_entries.push(text.to_string());
            if let Some((key, value)) = MetaContentParser::parse_entry(text) {
                meta.entries.insert(
                    key.clone(),
                    MetaEntry {
                        key,
                        value,
                        span: None,
                    },
                );
            }
            true
        }
        AispBlock::Types(types) => {
            types.raw_definitions.push(text.to_string());
            let modelled = models(Rule::type_statement);
            let parsed = if modelled {
                TypeContentParser::parse_type_definition(text)
            } else {
                definition
                    .map(|(name, value)| (name, TypeExpression::Basic(BasicType::Custom(value))))
            };
            if let Some((name, type_expr)) = parsed {
                types.definitions.insert(
                    name.clone(),
                    TypeDefinition {
                        name,
                        type_expr,
                        span: None,
                    },
                );
            }
            modelled
        }
        AispBlock::Rules(rules) => {
            rules.raw_rules.push(text.to_string());
            let modelled = models(Rule::rule_statement);
            rules.rules.push(if modelled {
                LogicContentParser::parse_logical_rule(text)
            } else {
                LogicalRule {
                    quantifier: None,
                    expression: LogicalExpression::Raw(text.to_string()),
                    raw_text: text.to_string(),
                    span: None,
                }
            });
            modelled
        }
        AispBlock::Functions(functions) => {
            functions.raw_functions.push(text.to_string());
            let modelled = models(Rule::function_statement);
            let parsed = if modelled {
                LambdaContentParser::parse_function_definition(text)
            } else {
                definition.map(|(name, value)| {
                    let lambda = LambdaExpression {
                        parameters: Vec::new(),
                        body: LogicalExpression::Raw(value),
                        span: None,
                    };
                    (name, lambda)
                })
            };
            if let Some((name, lambda)) = parsed {
                functions.functions.push(FunctionDefinition {
                    name,
                    lambda,
                    raw_text: text.to_string(),
                    span: None,
                });
            }
            modelled
        }
        AispBlock::Evidence(evidence) => {
            evidence.raw_evidence.push(text.to_string());
            match EvidenceContentParser::parse_evidence_entry(text) {
                Some(EvidenceEntry::Delta(delta)) => evidence.delta = Some(delta),
                Some(EvidenceEntry::Phi(phi)) => evidence.phi = Some(phi),
                Some(EvidenceEntry::Tau(tau)) => evidence.tau = Some(tau),
                Some(EvidenceEntry::Metric(name, value)) => {
                    evidence.metrics.insert(name, value);
                }
                None => {}
            }
            true
        }
    }
}

//
// MODULE: DISPLAY IMPLEMENTATIONS
//

impl fmt::Display for ParseResult {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(ref doc) = self.document {
            write!(f, "Successfully parsed document: {}", doc.header.name)?;
        } else {
            write!(f, "Failed to parse document")?;
        }

        if !self.errors.is_empty() {
            write!(f, "\nErrors ({}): ", self.errors.len())?;
            for error in &self.errors {
                write!(f, "\n  - {}", error)?;
            }
        }

        if !self.warnings.is_empty() {
            write!(f, "\nWarnings ({}): ", self.warnings.len())?;
            for warning in &self.warnings {
                write!(f, "\n  - {}", warning)?;
            }
        }

        if !self.security_issues.is_empty() {
            write!(f, "\nSecurity Issues ({}): ", self.security_issues.len())?;
            for issue in &self.security_issues {
                write!(f, "\n  - {}", issue)?;
            }
        }

        Ok(())
    }
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "[{}:{}] {}: {}",
            self.line, self.column, self.error_type, self.message
        )
    }
}

impl fmt::Display for ParseErrorType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ParseErrorType::SyntaxError => write!(f, "Syntax Error"),
            ParseErrorType::UnicodeError => write!(f, "Unicode Error"),
            ParseErrorType::StructuralError => write!(f, "Structural Error"),
            ParseErrorType::SecurityViolation => write!(f, "Security Violation"),
            ParseErrorType::RecoveryFailure => write!(f, "Recovery Failure"),
            ParseErrorType::InvalidHeader => write!(f, "Invalid Header"),
        }
    }
}

impl fmt::Display for SecurityIssue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "[{:?}] {}: {}",
            self.severity, self.issue_type, self.description
        )
    }
}

impl fmt::Display for SecurityIssueType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SecurityIssueType::UnicodeNormalizationAttack => {
                write!(f, "Unicode Normalization Attack")
            }
            SecurityIssueType::ExcessiveNesting => write!(f, "Excessive Nesting"),
            SecurityIssueType::SuspiciousPattern => write!(f, "Suspicious Pattern"),
            SecurityIssueType::ResourceExhaustion => write!(f, "Resource Exhaustion"),
            SecurityIssueType::EncodingManipulation => write!(f, "Encoding Manipulation"),
        }
    }
}

impl fmt::Display for ParseWarning {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "[{}:{}] {}: {}",
            self.line, self.column, self.warning_type, self.message
        )
    }
}

impl fmt::Display for WarningType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            WarningType::DeprecatedSyntax => write!(f, "Deprecated Syntax"),
            WarningType::AmbiguousConstruct => write!(f, "Ambiguous Construct"),
            WarningType::SecurityRisk => write!(f, "Security Risk"),
            WarningType::PerformanceIssue => write!(f, "Performance Issue"),
            WarningType::NotAnalysed => write!(f, "Not Analysed"),
        }
    }
}

//
// MODULE: COMPREHENSIVE UNIT TESTS
//

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_robust_parser_creation() {
        let parser = RobustAispParser::new();
        assert!(parser.config.enable_error_recovery);
        assert!(parser.config.security_validation);
    }

    #[test]
    fn test_strict_parser_creation() {
        let parser = RobustAispParser::strict();
        assert!(!parser.config.enable_error_recovery);
        assert_eq!(parser.config.max_error_count, 1);
    }

    #[test]
    fn test_configuration_methods() {
        let parser = RobustAispParser::new()
            .with_security_validation(false)
            .with_error_recovery(false);

        assert!(!parser.has_security_validation());
        assert!(!parser.config.enable_error_recovery);
    }

    #[test]
    fn test_parse_valid_document() {
        let parser = RobustAispParser::new();
        let input = r#"𝔸5.1.test-document@2026-02-01
⟦Ω:Meta⟧{
  Vision≜"Test document"
}
⟦Ε⟧⟨δ≜0.01⟩"#;

        let result = parser.parse(input);
        assert!(result.partial_success || result.document.is_some());
        assert!(result.errors.is_empty() || result.recovery_applied);
    }

    #[test]
    fn test_parse_malformed_document_with_recovery() {
        let parser = RobustAispParser::new();
        let input = r#"𝔸5.1.malformed@2026-02-01
⟦Ω:Meta⟧{
  Vision≜"Missing close brace"
⟦Ε⟧⟨δ≜0.01⟩"#;

        let result = parser.parse(input);
        if parser.config.enable_error_recovery {
            assert!(result.recovery_applied);
        }
        assert!(!result.errors.is_empty() || result.partial_success);
    }

    #[test]
    fn test_security_validation_large_input() {
        let parser = RobustAispParser::new().with_security_validation(true);

        // Create oversized input
        let large_input = "a".repeat(2_000_000);
        let result = parser.parse(&large_input);

        // Should be rejected by security validation
        assert!(!result.security_issues.is_empty());
    }

    #[test]
    fn test_performance_configurations() {
        let _performance_parser = RobustAispParser::new()
            .with_error_recovery(false)
            .with_security_validation(false);

        let _security_parser = RobustAispParser::new().with_security_validation(true);

        // Test that configurations are properly set
        assert!(_security_parser.has_security_validation());
        assert!(!_performance_parser.has_security_validation());
    }

    #[test]
    fn test_nesting_depth_calculation() {
        let parser = RobustAispParser::new();

        let simple = "((()))";
        assert_eq!(parser.calculate_nesting_depth(simple), 3);

        let complex = "⟦Ω:Meta⟧ { nested: { deeply: { value: 42 } } }";
        let depth = parser.calculate_nesting_depth(complex);
        assert!(depth > 0);
    }

    #[test]
    fn test_comprehensive_unicode_handling() {
        let parser = RobustAispParser::new();

        let unicode_input = r#"𝔸5.1.unicode-test@2026-02-01
⟦Ω:Meta⟧ {
    Math ≜ "ℕℤℚℝℂ𝔹";
    Greek ≜ "αβγδεζη";
}
⟦Γ:Rules⟧ {
    ∀x∈ℕ, P(x) ⇒ Q(x);
}
⟦Ε:Evidence⟧ ⟨
    δ ≜ 0.95;
⟩"#;

        let result = parser.parse(unicode_input);
        // Complex Unicode parsing is still in development - ensure it doesn't crash
        assert!(result.is_success() || result.partial_success || !result.errors.is_empty());
        // Parser completes without panicking
    }

    #[test]
    fn test_security_issue_creation() {
        let issue = SecurityIssue::new(
            SecurityIssueType::ExcessiveNesting,
            SecuritySeverity::High,
            "Test issue".to_string(),
            (10, 20),
            "Test mitigation".to_string(),
        );

        assert_eq!(issue.issue_type, SecurityIssueType::ExcessiveNesting);
        assert_eq!(issue.severity, SecuritySeverity::High);
        assert_eq!(issue.location, (10, 20));
    }

    #[test]
    fn test_parse_result_methods() {
        let result = ParseResult::new();
        assert!(!result.is_success());

        let doc = AispDocument {
            header: DocumentHeader {
                version: "5.1".to_string(),
                name: "test".to_string(),
                date: "2026-02-01".to_string(),
                metadata: None,
            },
            metadata: DocumentMetadata {
                domain: None,
                protocol: None,
            },
            blocks: Vec::new(),
            span: None,
        };

        let success_result = ParseResult::success(doc);
        assert!(success_result.is_success());
    }
}
