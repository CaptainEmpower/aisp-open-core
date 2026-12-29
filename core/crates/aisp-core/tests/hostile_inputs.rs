//! Small documents built to exhaust the parser's stack or time. Each of these
//! once aborted the process, panicked, or ran for more than ten seconds.

use aisp_core::validator::{AispValidator, ValidationConfig};
use std::time::{Duration, Instant};

fn document(rules: &str) -> String {
    format!(
        "𝔸5.1.hostile@2026-01-01\n⟦Ω:Meta⟧{{\n  domain≜\"t\"\n}}\n⟦Σ:Types⟧{{\n  T≜ℕ\n}}\n\
         ⟦Γ:Rules⟧{{\n{rules}\n}}\n⟦Λ:Funcs⟧{{\n  f≜λx.x\n}}\n⟦Ε⟧⟨δ≜0.8;φ≜100;τ≜◊⁺⁺⟩\n"
    )
}

#[test]
fn hostile_rules_are_rejected_quickly() {
    let cases = [
        ("implication chain", format!("{}x", "x→".repeat(20_000))),
        ("negation chain", format!("{}x", "¬".repeat(50_000))),
        (
            "unterminated ifs",
            format!("{}x", "if x then ".repeat(3_000)),
        ),
        ("quantifier nest", format!("{}(", "∀x∈ℕ:".repeat(24))),
        ("deep quantifiers", format!("{}x≡x", "∀x∈ℕ:".repeat(25_000))),
        (
            "brackets",
            format!("{}x{}", "(".repeat(20_000), ")".repeat(20_000)),
        ),
        (
            "brackets after closers",
            format!("{}{}x", ")".repeat(20_000), "(".repeat(20_000)),
        ),
        ("indexing", format!("{}x", "a[".repeat(20_000))),
        ("power set of a name", "𝒫A".to_string()),
        ("negated operator name", "¬OR".to_string()),
        ("negated operator names", "p∧¬AND∨(¬XOR)".to_string()),
        (
            "cyclic power set",
            "x≡x\n}\n⟦Σ:T⟧{\nS≜𝒫(S)\n}\n⟦Γ:R⟧{\n∀x∈S:x≡x".to_string(),
        ),
        ("marks", "²".repeat(100_000)),
    ];

    for (name, rules) in cases {
        let start = Instant::now();
        let result = AispValidator::with_config(ValidationConfig {
            enable_formal_verification: true,
            ..ValidationConfig::default()
        })
        .validate(&document(&rules));
        // Generous for a loaded CI machine running a debug build.
        assert!(start.elapsed() < Duration::from_secs(10), "{name} was slow");
        assert!(!result.valid, "{name} was reported as formally verified");
    }
}

/// Whatever the symbols, reading them ends without a panic.
#[test]
fn random_notation_is_read_without_a_panic() {
    const SYMBOLS: &str = "x f T ℕ ℝ⁷⁶⁸ 𝒫( ( ) ⟨ ⟩ { } [ ] | ‖ , ; : . ≜ ≔ λ ∀ ∃! ∈ ∧ ∨ ¬ ⇒ ⇔ → \
        ≡ < + - * / ^ ∘ ⊕ ∪ ² ⁿ □ ◊⁺ if then else case[ 1 0.5 \"s\" ' ⟦Γ⟧ ⊢ ∎ // #";
    let symbols: Vec<&str> = SYMBOLS.split_whitespace().collect();
    let mut state = 0x2545_f491_4f6c_dd1d_u64;
    let mut random = |bound: usize| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state % bound as u64) as usize
    };
    let parser = aisp_core::parser::RobustAispParser::new();
    for _ in 0..3_000 {
        let mut statements = || {
            let mut text = String::new();
            for _ in 0..random(30) {
                text += symbols[random(symbols.len())];
                text += ["", "", " ", "\n"][random(4)];
            }
            text
        };
        let (types, functions) = (statements(), statements());
        let source = document(&statements())
            .replace("T≜ℕ", &format!("T≜{types}"))
            .replace("f≜λx.x", &format!("f≜λx.{functions}"));
        parser.parse(&source);
    }
}
