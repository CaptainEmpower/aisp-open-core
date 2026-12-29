//! Solver-backed verification of `⟦Γ⟧` rules.
//!
//! Each rule is parsed in full, its `⟦Λ⟧` definitions are unfolded, and its
//! *negation* is given to Z3:
//!
//! - `unsat` → [`RuleOutcome::Proved`]: no assignment violates the rule;
//! - `sat` → [`RuleOutcome::Refuted`], with the violating assignment;
//! - a timeout, or anything outside the fragment → [`RuleOutcome::Unknown`].
//!
//! No other path yields `Proved`, and a document with no rules is not verified.
//!
//! # Fragment
//!
//! - Quantifiers `∀`/`∃` over `ℕ ℤ ℝ 𝔹`, `𝒫(T)` of those, and `⟦Σ⟧` aliases;
//!   every variable must be bound.
//! - `¬ ∧ ∨ ⇒ ⇔`, `= ≡ ≠ ≢ < ≤ > ≥`, `+ - *`, `%` by a positive literal,
//!   `∈ ∉ ⊆ ∪ ∩ ∅`, and calls to non-recursive `⟦Λ⟧` definitions.
//! - `ℕ` subtraction is integer subtraction (`2-3` is `-1`).
//!
//! Temporal operators, refinement, enumeration and record types, and undefined
//! predicates are outside it.

mod encode;
mod syntax;

pub(crate) use syntax::is_built_in;

use crate::ast::canonical::{CanonicalAispBlock, CanonicalAispDocument};
use crate::parser::notation::defined_names;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::time::{Duration, Instant};

/// What the solver established about one rule.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum RuleOutcome {
    /// The rule's negation is unsatisfiable.
    Proved,
    /// The rule is false; the string describes a violating assignment.
    Refuted { counterexample: String },
    /// Nothing was established.
    Unknown { reason: String },
}

/// Result for one `⟦Γ⟧` rule.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RuleResult {
    /// Rule text as written.
    pub rule: String,
    #[serde(flatten)]
    pub outcome: RuleOutcome,
    /// SMT-LIB query that was checked (the rule's negation), if one was built.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub query: Option<String>,
    /// Time spent on this rule.
    pub time: Duration,
}

/// Results for every rule in a document.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct RuleVerificationReport {
    pub rules: Vec<RuleResult>,
}

impl RuleVerificationReport {
    pub fn proved(&self) -> usize {
        self.count(|o| matches!(o, RuleOutcome::Proved))
    }

    pub fn refuted(&self) -> usize {
        self.count(|o| matches!(o, RuleOutcome::Refuted { .. }))
    }

    pub fn unknown(&self) -> usize {
        self.count(|o| matches!(o, RuleOutcome::Unknown { .. }))
    }

    /// True only if there is at least one rule and every rule was proved.
    pub fn all_proved(&self) -> bool {
        !self.rules.is_empty() && self.proved() == self.rules.len()
    }

    fn count(&self, f: impl Fn(&RuleOutcome) -> bool) -> usize {
        self.rules.iter().filter(|r| f(&r.outcome)).count()
    }
}

/// Verify every `⟦Γ⟧` rule of `document`.
///
/// `document` must be the whole document: blocks a parser dropped are invisible
/// here, so callers must also check the parser's errors.
pub fn verify_rules(
    document: &CanonicalAispDocument,
    timeout_per_rule: Duration,
    total_timeout: Duration,
) -> RuleVerificationReport {
    let start = Instant::now();
    let defs = definitions(document);
    // Their meaning is built in, so another cannot be honoured.
    let mut defined = defs.types.keys().chain(defs.functions.keys());
    let redefined = defined.find(|n| syntax::is_built_in(n) && is_used(document, n));
    let rules = rule_texts(document)
        .into_iter()
        .map(|rule| {
            let rule_start = Instant::now();
            let budget = timeout_per_rule.min(total_timeout.saturating_sub(start.elapsed()));
            let (outcome, query) = match redefined {
                Some(name) => {
                    let reason = format!("the document redefines '{name}'");
                    (RuleOutcome::Unknown { reason }, None)
                }
                None => verify_rule(rule, &defs, budget),
            };
            RuleResult {
                rule: rule.trim().to_string(),
                outcome,
                query,
                time: rule_start.elapsed(),
            }
        })
        .collect();
    RuleVerificationReport { rules }
}

fn verify_rule(
    rule: &str,
    defs: &encode::Definitions,
    budget: Duration,
) -> (RuleOutcome, Option<String>) {
    let query = match syntax::parse_rule(rule).and_then(|e| encode::negated_query(&e, defs)) {
        Ok(q) => q,
        Err(reason) => return (RuleOutcome::Unknown { reason }, None),
    };
    let outcome = if budget < Duration::from_millis(1) {
        RuleOutcome::Unknown {
            reason: "verification time budget exhausted".to_string(),
        }
    } else {
        check(&query, budget)
    };
    (outcome, Some(query.smt))
}

/// Limit the memory Z3 may use, in megabytes. A query that needs more is unknown.
///
/// Z3 has one limit for the whole process: it covers all threads together, and any
/// other use of Z3. So this crate never sets it by itself; an application that reads
/// documents it does not trust should, once, before the first verification.
#[cfg(feature = "z3-verification")]
pub fn limit_solver_memory(megabytes: u32) {
    z3::set_global_param("memory_max_size", &megabytes.to_string());
}

#[cfg(feature = "z3-verification")]
fn check(query: &encode::Query, budget: Duration) -> RuleOutcome {
    use z3::{Params, SatResult, Solver};

    let solver = Solver::new();
    let mut params = Params::new();
    // Z3 reads 2^32-1 as "no timeout", so stay below it.
    let ms = budget.as_millis().clamp(1, u32::MAX as u128 - 1) as u32;
    params.set_u32("timeout", ms);
    // Never run unbounded: if the limit is not accepted, do not query.
    if let Err(e) = solver.set_params(&params) {
        return RuleOutcome::Unknown {
            reason: format!("solver rejected its time limit: {e}"),
        };
    }
    // A query that loads only in part must never be judged.
    let loaded = solver.load_smtlib2(query.smt.as_str());
    if loaded.is_err() || solver.get_assertions().len() != query.assertions {
        return RuleOutcome::Unknown {
            reason: "internal error: the solver rejected the generated query".to_string(),
        };
    }
    match solver.check() {
        SatResult::Unsat => RuleOutcome::Proved,
        SatResult::Sat => RuleOutcome::Refuted {
            counterexample: solver
                .get_model()
                .map(|m| describe_model(&m.to_string()))
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "false for every assignment".to_string()),
        },
        SatResult::Unknown => RuleOutcome::Unknown {
            reason: format!(
                "solver gave up: {}",
                solver
                    .get_reason_unknown()
                    .unwrap_or_else(|| "no reason given".to_string())
            ),
        },
    }
}

#[cfg(not(feature = "z3-verification"))]
fn check(_query: &encode::Query, _budget: Duration) -> RuleOutcome {
    RuleOutcome::Unknown {
        reason: "built without the z3-verification feature".to_string(),
    }
}

/// Turn Z3's `x!0 -> 1` lines into `x = 1`, dropping solver-internal symbols.
#[cfg(feature = "z3-verification")]
fn describe_model(model: &str) -> String {
    let mut lines: Vec<String> = model
        .lines()
        .filter_map(|line| {
            let (name, value) = line.split_once(" -> ")?;
            let (base, index) = name.rsplit_once('!')?;
            // `{` opens a function table, which only Z3's own symbols have.
            let ours = !base.contains('!')
                && index.chars().all(|c| c.is_ascii_digit())
                && value.trim() != "{";
            // No reader needs thousands of digits.
            let shown: String = value.chars().take(200).collect();
            let more = if shown.len() < value.len() { "…" } else { "" };
            ours.then(|| format!("{base} = {shown}{more}"))
        })
        .collect();
    lines.sort();
    lines.join(", ")
}

/// Rule texts, each once. The raw text is authoritative: the structured form
/// loses operators, and may be filled in twice for the same rule.
fn rule_texts(document: &CanonicalAispDocument) -> Vec<&str> {
    let mut texts = Vec::new();
    for block in &document.blocks {
        if let CanonicalAispBlock::Rules(rules) = block {
            if rules.raw_rules.is_empty() {
                texts.extend(rules.rules.iter().map(|r| r.raw_text.as_str()));
            } else {
                texts.extend(rules.raw_rules.iter().map(String::as_str));
            }
        }
    }
    texts
}

/// Whether a rule, or a definition it may depend on, contains `symbol`.
fn is_used(document: &CanonicalAispDocument, symbol: &str) -> bool {
    let holds = |texts: &[String]| texts.iter().any(|t| t.contains(symbol));
    rule_texts(document).iter().any(|t| t.contains(symbol))
        || document.blocks.iter().any(|block| match block {
            CanonicalAispBlock::Types(types) => holds(&types.raw_definitions),
            CanonicalAispBlock::Functions(functions) => {
                holds(&functions.raw_functions)
                    || functions
                        .functions
                        .iter()
                        .any(|f| f.raw_text.contains(symbol))
            }
            _ => false,
        })
}

fn definitions(document: &CanonicalAispDocument) -> encode::Definitions {
    let mut defs = encode::Definitions::default();
    // Names defined where the rules do not look. Of ⟦Χ⟧, which is not part of
    // `document`, the parser reports those that the rules use.
    let mut elsewhere = Vec::new();
    for block in &document.blocks {
        match block {
            CanonicalAispBlock::Types(types) => {
                for raw in &types.raw_definitions {
                    insert_unique(&mut defs.types, syntax::parse_type_definition(raw));
                }
                // A definition with no raw text cannot be checked, but it must
                // still hide a built-in type of the same name.
                for name in types.definitions.keys() {
                    defs.types
                        .entry(name.clone())
                        .or_insert_with(|| Err("no source text".to_string()));
                }
            }
            CanonicalAispBlock::Functions(functions) => {
                if functions.raw_functions.is_empty() {
                    for f in &functions.functions {
                        insert_unique(
                            &mut defs.functions,
                            syntax::parse_function_definition(&f.raw_text),
                        );
                    }
                }
                for raw in &functions.raw_functions {
                    insert_unique(&mut defs.functions, syntax::parse_function_definition(raw));
                }
            }
            CanonicalAispBlock::Rules(_) => {}
            CanonicalAispBlock::Meta(meta) => elsewhere.extend(&meta.raw_entries),
            CanonicalAispBlock::Evidence(evidence) => elsewhere.extend(&evidence.raw_evidence),
        }
    }
    for (name, function) in &mut defs.functions {
        let reason = match defs.types.contains_key(name) {
            true => "defined more than once",
            // It may still have the name of a built-in type.
            false => "defined in ⟦Λ⟧, not in ⟦Σ⟧",
        };
        if defs
            .types
            .insert(name.clone(), Err(reason.to_string()))
            .is_some()
        {
            *function = Err(reason.to_string());
        }
    }
    for name in elsewhere.into_iter().flat_map(|s| defined_names(s)) {
        let reason = "also defined outside ⟦Σ⟧ and ⟦Λ⟧".to_string();
        if let Some(function) = defs.functions.get_mut(&name) {
            *function = Err(reason.clone());
        }
        // Also hides a built-in type
        defs.types.insert(name, Err(reason));
    }
    defs
}

/// A name defined twice has no single meaning, so neither definition is used.
fn insert_unique<T>(
    map: &mut HashMap<String, Result<T, String>>,
    items: Vec<(String, Result<T, String>)>,
) {
    for (name, value) in items {
        map.entry(name)
            .and_modify(|v| *v = Err("defined more than once".to_string()))
            .or_insert(value);
    }
}

#[cfg(all(test, feature = "z3-verification"))]
mod tests;
