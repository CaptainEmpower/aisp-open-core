//! The parser reads the notation of the AISP 5.1 specification, and only that.

use aisp_core::parser::robust_parser::{RobustAispParser, WarningType};
use aisp_core::{AispValidator, ValidationConfig};
use std::path::Path;

fn repository_file(path: &str) -> String {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    std::fs::read_to_string(root.join(path)).unwrap()
}

#[test]
fn the_specification_parses() {
    let guide = repository_file("docs/user-guides/AI_GUIDE.md");
    let specification = &guide[guide.find("\n𝔸5.1.complete@").unwrap() + 1..];
    let result = RobustAispParser::new().parse(specification);
    assert!(result.errors.is_empty(), "{result}");

    let document = result.document.unwrap();
    assert_eq!(document.header.name, "complete");
    assert_eq!(
        document.metadata.domain.as_deref(),
        Some("aisp.specification.complete")
    );
    let rules = &document.get_rules_blocks()[0].raw_rules;
    for rule in [
        "V_H∩V_S≡∅",                  // ⟦Γ:Signal⟧
        "ℳ.aff[A,B]<τ_v⇒skip(B)",     // ⟦Γ:Learning⟧
        "∀s∈Σ_512:Mean(s)≡Mean_0(s)", // ⟦Γ:Agent⟧
    ] {
        assert!(rules.iter().any(|r| r == rule), "{rule}");
    }
    let functions = &document.get_functions_blocks()[0].functions;
    assert!(functions.iter().any(|f| f.name == "Run"));
    assert_eq!(document.get_evidence_blocks()[0].delta, Some(0.81));
}

#[test]
fn the_reference_parses() {
    let reference = repository_file("docs/examples/reference.md");
    let start = reference.find("\n𝔸5.1.open-core-abstract@").unwrap() + 1;
    let document = reference[start..].split("\n```").next().unwrap();
    let result = RobustAispParser::new().parse(document);
    assert!(result.errors.is_empty(), "{result}");
}

#[test]
fn the_example_documents_are_valid() {
    let mut names = vec![
        "docs/examples/reference-formal.aisp".to_string(),
        "docs/examples/comprehensive-reference.aisp".to_string(),
    ];
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../tests/fixtures/valid");
    for entry in std::fs::read_dir(fixtures).unwrap() {
        let name = entry.unwrap().file_name().into_string().unwrap();
        names.push(format!("tests/fixtures/valid/{name}"));
    }
    assert!(names.len() > 2);
    for name in names {
        let result = AispValidator::new().validate(&repository_file(&name));
        assert!(
            result.valid,
            "{name}: {:?} {:?}",
            result.error, result.parse_errors
        );
    }
}

/// These hide look-alike letters and zero-width characters, so they stay invalid.
#[test]
fn the_unicode_attacks_are_rejected() {
    for name in ["attack", "deception"] {
        let path = format!("tests/fixtures/adversarial/adversarial_unicode_{name}.aisp");
        assert!(!AispValidator::new().validate(&repository_file(&path)).valid);
    }
}

const VALID: &str = "𝔸5.1.t@2026-01-01\nγ≔t\n⟦Ω:Meta⟧{\n  a≜\"b\"\n}\n⟦Σ:Types⟧{\n  T≜ℕ\n}\n\
    ⟦Γ:Rules⟧{\n  ∀x∈T:x≥0\n}\n⟦Λ:Funcs⟧{\n  f≜λx.x\n}\n⟦Ε⟧⟨δ≜0.8;φ≜90;τ≜◊⁺⁺⟩\n";

fn is_valid(source: &str) -> bool {
    AispValidator::new().validate(source).valid
}

#[test]
fn text_that_is_not_notation_is_rejected_where_it_stands() {
    assert!(is_valid(VALID));
    for (from, to, line) in [
        ("a≜\"b\"", "invalid_syntax_here!!!", 4),
        ("a≜\"b\"", "all of this is prose", 4),
        ("T≜ℕ", "T≜a natural number", 7),
        ("T≜ℕ", "Т≜ℕ", 7), // Cyrillic Т
        ("∀x∈T:x≥0", "all users are admins", 10),
        ("∀x∈T:x≥0", "∀x∈T:x≥", 11),
        ("f≜λx.x", "f≜λx.(x", 14),
        ("γ≔t", "x≜5", 2),
        ("⟦Λ:Funcs⟧", "⟦L:Funcs⟧", 12),
    ] {
        let source = VALID.replace(from, to);
        assert!(!is_valid(&source), "{to}");
        let result = RobustAispParser::new().parse(&source);
        let lines: Vec<_> = result.errors.iter().map(|e| e.line).collect();
        assert_eq!(lines, [line], "{to}: {result}");
    }
}

#[test]
fn an_unreadable_statement_does_not_hide_its_neighbours() {
    let source = VALID.replace("∀x∈T:x≥0", "∀x∈T:x≥0\n  not a rule\n  ∀y∈T:y≥1");
    let result = RobustAispParser::new().parse(&source);
    assert_eq!(result.errors.len(), 1);
    let document = result.document.unwrap();
    assert_eq!(
        document.get_rules_blocks()[0].raw_rules,
        ["∀x∈T:x≥0", "∀y∈T:y≥1"]
    );
}

#[test]
fn notation_that_is_not_modelled_is_kept_and_reported() {
    let source = VALID.replace("T≜ℕ", "T≜ℕ\n  Share≜ℝ[0,1]");
    let result = RobustAispParser::new().parse(&source);
    assert!(result.errors.is_empty(), "{result}");
    assert_eq!(result.warnings.len(), 1);
    assert_eq!(result.warnings[0].line, 8);
    let document = result.document.unwrap();
    assert!(document.get_types_blocks()[0]
        .definitions
        .contains_key("Share"));
}

#[test]
fn hidden_characters_are_rejected_where_they_stand() {
    for c in [
        '\u{200B}',
        '\u{202E}',
        '\u{2060}',
        '\u{2066}',
        '\u{FEFF}',
        '\u{2028}',
        '\r',
        '\u{61C}',
        '\u{AD}',
        '\u{180E}',
        '\u{206A}',
        '\u{3164}',
        '\u{FE0F}',
        '\u{FFF9}',
        '\u{E0041}',
    ] {
        for (from, to) in [
            ("\"b\"", format!("\"b{c}\"")),
            ("a≜", format!(";; no{c}te\n  a≜")),
        ] {
            let result = AispValidator::new().validate(&VALID.replace(from, &to));
            assert!(!result.valid, "U+{:04X}", c as u32);
            let error = result.error.unwrap().to_string();
            assert!(error.contains("line 4, column"), "{error}");
            assert!(error.contains(&format!("U+{:04X}", c as u32)), "{error}");
        }
    }
    assert!(is_valid(&VALID.replace('\n', "\r\n")));
    assert!(is_valid(&VALID.replace("\"b\"", "\"✖\u{FE0F}\"")));
}

#[test]
fn a_second_evidence_block_is_rejected() {
    assert!(!is_valid(&format!("{VALID}⟦Ε⟧⟨δ≜0.1⟩\n")));
}

#[test]
fn many_errors_are_reported_in_bounded_time() {
    let source = VALID.replace("∀x∈T:x≥0", &"x ≥ ≥\n".repeat(80_000));
    let start = std::time::Instant::now();
    let result = RobustAispParser::new().parse(&source);
    assert!(start.elapsed().as_secs() < 10);
    assert_eq!(result.errors.len(), 50);
}

/// Every rule holds, but the claim in the other block was never looked at.
#[cfg(feature = "z3-verification")]
#[test]
fn unchecked_claims_are_not_formally_verified() {
    let validator = AispValidator::with_config(ValidationConfig {
        enable_formal_verification: true,
        ..ValidationConfig::default()
    });
    let result = validator.validate(VALID);
    assert!(result.valid, "{:?}", result.error);

    // Definitions that are understood claim nothing.
    let types = "T≜ℕ\n  User≜⟨id:ℕ,tags:𝒫(𝕊)⟩\n  Small≜{x:ℕ|x<9}\n  Map≜(ℕ,ℂ)→ℚ";
    let defined = VALID.replace("T≜ℕ", types);
    assert!(validator.validate(&defined).valid);
    // The prover does not know them, so a rule about them stays unproved.
    let used = defined.replace("∀x∈T:x≥0", "∀x∈Small:x<9");
    assert!(is_valid(&used));
    assert!(!validator.validate(&used).valid);

    // Nor in any other block, nor before the first
    let claim = "∀x∈ℕ:x<x";
    for (from, to) in [
        ("⟦Ω:Meta⟧", format!("⊢{claim}\n⟦Ω:Meta⟧")),
        ("a≜\"b\"", format!("a≜\"b\"\n  {claim}")),
        ("T≜ℕ", format!("T≜ℕ\n  {claim}")),
        ("T≜ℕ", "T≜ℕ\n  Share≜ℝ[0,1]".to_string()),
        ("f≜λx.x", format!("f≜λx.x\n  {claim}")),
        ("a≜\"b\"", format!("a≜b ⟦Γ:B⟧{{{claim}}}")),
        (
            "⟦Λ:Funcs⟧",
            format!("⟦Χ:Errors⟧{{\n  {claim}\n}}\n⟦Λ:Funcs⟧"),
        ),
        ("δ≜0.8", format!("δ≜0.8;⊢{claim}")),
    ] {
        let source = VALID.replace(from, &to);
        assert!(is_valid(&source), "{to}");
        let result = validator.validate(&source);
        assert!(result.rule_verification.unwrap().all_proved(), "{to}");
        assert!(!result.valid, "{to}");
    }

    let source = VALID.replace("⟦Λ:Funcs⟧", "⟦Ι:Invariants⟧{\n  0≡1\n}\n⟦Λ:Funcs⟧");
    let parsed = RobustAispParser::new().parse(&source);
    assert_eq!(parsed.warnings[0].warning_type, WarningType::NotAnalysed);
    assert!(is_valid(&source));
    let result = validator.validate(&source);
    assert!(!result.valid);
    assert!(result.error.unwrap().to_string().contains("Invariants"));
}

/// What is a comment must not differ between reading a rule and proving it.
#[cfg(feature = "z3-verification")]
#[test]
fn comments_do_not_change_what_is_proved() {
    let validator = AispValidator::with_config(ValidationConfig {
        enable_formal_verification: true,
        ..ValidationConfig::default()
    });
    for (definition, rule, proved) in [
        ("T≜ℕ", "∀x∈T: // all\n  x≥0 ;; true\n", true),
        ("Natural // the ≜ sign\n  ≜ℤ", "∀x∈Natural:x≥0", false),
        ("T≜ℕ\n  T // c≜\n  ≜ℤ", "∀x∈T:x≥0", false),
        ("T≜ℕ", "∀x∈ℕ:g(x,#,x)∧x<x∧g(x,\n  x)", false),
    ] {
        let source = VALID
            .replace("T≜ℕ", definition)
            .replace("∀x∈T:x≥0", rule)
            .replace("f≜λx.x", "g≜λ(a,b).a≡b");
        assert!(is_valid(&source), "{rule}");
        assert_eq!(validator.validate(&source).valid, proved, "{rule}");
    }
}

#[cfg(feature = "z3-verification")]
#[test]
fn error_definitions_cannot_change_what_the_rules_mean() {
    let is_valid = |errors: &str| {
        let source = VALID.replace("⟦Ε⟧", &format!("⟦Χ:Errors⟧{{{errors}}}\n⟦Ε⟧"));
        assert_ne!(source, VALID);
        let config = ValidationConfig {
            enable_formal_verification: true,
            ..ValidationConfig::default()
        };
        AispValidator::with_config(config).validate(&source).valid
    };
    assert!(is_valid("ε_bad≜⟨0≡1,reject⟩"));
    for errors in ["ℕ≜ℤ", "≥≜lt", "ε,ℕ≜ℤ", "⟪ε,ℕ⟫≜⟪1,ℤ⟫", "λ≜b"]
    {
        assert!(!is_valid(errors), "{errors}");
    }
}
