//! Random rules, checked against direct evaluation: a proved rule must hold at
//! every point of a small grid, and a counterexample must make its rule false.

#![cfg(feature = "property-testing")]

use aisp_core::rule_verification::RuleOutcome;
use aisp_core::validator::{AispValidator, ValidationConfig};
use proptest::prelude::*;

#[derive(Debug, Clone)]
enum Term {
    X,
    Y,
    Number(i64),
    Add(Box<Term>, Box<Term>),
    Subtract(Box<Term>, Box<Term>),
    Scale(i64, Box<Term>),
}

#[derive(Debug, Clone)]
enum Formula {
    Compare(&'static str, Term, Term),
    Not(Box<Formula>),
    Join(&'static str, Box<Formula>, Box<Formula>),
}

impl Term {
    fn text(&self) -> String {
        match self {
            Term::X => "x".to_string(),
            Term::Y => "y".to_string(),
            Term::Number(n) => n.to_string(),
            Term::Add(a, b) => format!("({}+{})", a.text(), b.text()),
            Term::Subtract(a, b) => format!("({}-{})", a.text(), b.text()),
            Term::Scale(n, a) => format!("({n}*{})", a.text()),
        }
    }

    fn value(&self, x: i64, y: i64) -> i64 {
        match self {
            Term::X => x,
            Term::Y => y,
            Term::Number(n) => *n,
            Term::Add(a, b) => a.value(x, y) + b.value(x, y),
            Term::Subtract(a, b) => a.value(x, y) - b.value(x, y),
            Term::Scale(n, a) => n * a.value(x, y),
        }
    }
}

impl Formula {
    fn text(&self) -> String {
        match self {
            Formula::Compare(op, a, b) => format!("({}{op}{})", a.text(), b.text()),
            Formula::Not(a) => format!("(¬{})", a.text()),
            Formula::Join(op, a, b) => format!("({}{op}{})", a.text(), b.text()),
        }
    }

    fn holds(&self, x: i64, y: i64) -> bool {
        match self {
            Formula::Compare(op, a, b) => {
                let (a, b) = (a.value(x, y), b.value(x, y));
                match *op {
                    "<" => a < b,
                    "≤" => a <= b,
                    "≥" => a >= b,
                    "≡" => a == b,
                    _ => a != b,
                }
            }
            Formula::Not(a) => !a.holds(x, y),
            Formula::Join(op, a, b) => {
                let (a, b) = (a.holds(x, y), b.holds(x, y));
                match *op {
                    "∧" => a && b,
                    "∨" => a || b,
                    _ => !a || b,
                }
            }
        }
    }
}

fn term() -> impl Strategy<Value = Term> {
    let leaf = prop_oneof![
        Just(Term::X),
        Just(Term::Y),
        (0i64..4).prop_map(Term::Number)
    ];
    leaf.prop_recursive(2, 6, 2, |inner| {
        prop_oneof![
            (inner.clone(), inner.clone()).prop_map(|(a, b)| Term::Add(a.into(), b.into())),
            (inner.clone(), inner.clone()).prop_map(|(a, b)| Term::Subtract(a.into(), b.into())),
            (0i64..4, inner).prop_map(|(n, a)| Term::Scale(n, a.into())),
        ]
    })
}

fn formula() -> impl Strategy<Value = Formula> {
    let compare = prop::sample::select(vec!["<", "≤", "≥", "≡", "≢"]);
    let leaf = (compare, term(), term()).prop_map(|(op, a, b)| Formula::Compare(op, a, b));
    leaf.prop_recursive(3, 8, 2, |inner| {
        let join = prop::sample::select(vec!["∧", "∨", "⇒"]);
        prop_oneof![
            inner.clone().prop_map(|a| Formula::Not(a.into())),
            (join, inner.clone(), inner).prop_map(|(op, a, b)| Formula::Join(
                op,
                a.into(),
                b.into()
            )),
        ]
    })
}

/// The value the counterexample `x = 1, y = -2` gives `name`. A variable it
/// leaves out does not matter.
fn assigned(counterexample: &str, name: &str) -> i64 {
    counterexample
        .split(',')
        .filter_map(|part| part.split_once('='))
        .find(|(variable, _)| variable.trim() == name)
        .map_or(0, |(_, value)| {
            let digits: String = value
                .chars()
                .filter(|c| c.is_ascii_digit() || *c == '-')
                .collect();
            digits.parse().expect(counterexample)
        })
}

proptest! {
    #![proptest_config(ProptestConfig { failure_persistence: None, ..ProptestConfig::with_cases(400) })]

    #[test]
    fn verdicts_agree_with_evaluation(naturals: bool, body in formula()) {
        let (set, low) = if naturals { ("ℕ", 0) } else { ("ℤ", -8) };
        let rule = format!("∀x∈{set}:∀y∈{set}:{}", body.text());
        let source = format!("𝔸5.1.random@2026-12-29\n⟦Γ:Rules⟧{{\n  {rule}\n}}\n");
        let validator = AispValidator::with_config(ValidationConfig {
            enable_formal_verification: true,
            ..ValidationConfig::default()
        });
        let result = validator.validate(&source);
        prop_assert!(result.parse_errors.is_empty(), "{rule}: {:?}", result.parse_errors);
        let report = result.rule_verification.unwrap();
        match &report.rules[0].outcome {
            RuleOutcome::Proved => {
                for x in low..=8 {
                    for y in low..=8 {
                        prop_assert!(body.holds(x, y), "proved, but false at {x}, {y}: {rule}");
                    }
                }
            }
            RuleOutcome::Refuted { counterexample } => {
                let (x, y) = (assigned(counterexample, "x"), assigned(counterexample, "y"));
                prop_assert!(!naturals || (x >= 0 && y >= 0), "{rule}: {counterexample}");
                prop_assert!(!body.holds(x, y), "true at {counterexample}: {rule}");
            }
            RuleOutcome::Unknown { reason } => prop_assert!(false, "{rule}: {reason}"),
        }
    }
}
