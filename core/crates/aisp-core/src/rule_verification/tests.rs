use super::*;
use crate::ast::canonical::{
    DocumentHeader, DocumentMetadata, FunctionsBlock, RulesBlock, TypesBlock,
};

fn report(types: &[&str], functions: &[&str], rules: &[&str]) -> RuleVerificationReport {
    let own = |xs: &[&str]| xs.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    let document = CanonicalAispDocument {
        header: DocumentHeader::new("5.1".into(), "t".into(), "2026-01-01".into()),
        metadata: DocumentMetadata {
            domain: None,
            protocol: None,
        },
        blocks: vec![
            CanonicalAispBlock::Types(TypesBlock {
                definitions: HashMap::new(),
                raw_definitions: own(types),
                span: None,
            }),
            CanonicalAispBlock::Functions(FunctionsBlock {
                functions: vec![],
                raw_functions: own(functions),
                span: None,
            }),
            CanonicalAispBlock::Rules(RulesBlock {
                rules: vec![],
                raw_rules: own(rules),
                span: None,
            }),
        ],
        span: None,
    };
    verify_rules(&document, Duration::from_secs(10), Duration::from_secs(60))
}

fn outcome(rule: &str) -> RuleOutcome {
    report(&[], &[], &[rule]).rules.remove(0).outcome
}

#[track_caller]
fn proved(rule: &str) {
    assert_eq!(outcome(rule), RuleOutcome::Proved, "{rule}");
}

#[track_caller]
fn refuted(rule: &str) {
    let o = outcome(rule);
    assert!(matches!(o, RuleOutcome::Refuted { .. }), "{rule}: {o:?}");
}

#[track_caller]
fn unknown(o: RuleOutcome, needle: &str) {
    match o {
        RuleOutcome::Unknown { reason } if reason.contains(needle) => {}
        other => panic!("expected Unknown containing {needle:?}, got {other:?}"),
    }
}

#[test]
fn domains_are_respected() {
    proved("∀x∈ℕ:x≥0");
    refuted("∀x∈ℤ:x≥0");
    proved("∀x∈ℤ:x>0⇒x≥1");
    refuted("∀x∈ℝ:x>0⇒x≥1");
    refuted("∃x∈ℕ:x+1=0");
    proved("∃x∈ℤ:x+1=0");
    // A set of naturals holds no negative number; a set of integers may.
    proved("∀a∈𝒫(ℕ),x∈ℤ:x∈a⇒x≥0");
    refuted("∀a∈𝒫(ℤ),x∈ℤ:x∈a⇒x≥0");
}

#[test]
fn both_quantifier_forms_and_nesting() {
    proved("∀x:ℕ→x≥0");
    proved("∀x:ℕ.x≥0");
    proved("∀x∈ℕ:∃y∈ℕ:y>x");
    refuted("∃y∈ℕ:∀x∈ℕ:y>x");
}

#[test]
fn precedence() {
    // ∧ binds tighter than ∨, and ⇒ is right-associative.
    proved("∀p,q∈𝔹:p∨q∧⊥⇔p");
    refuted("∀p∈𝔹:p⇒p⇒⊥");
    proved("∀p,q∈𝔹:p⇒q⇒p");
    proved("∀a,b∈ℤ:a-b-b=a-(b+b)");
    proved("∀a,b∈ℤ:¬a<b⇔a≥b");
}

#[test]
fn sets() {
    proved("∀a,b∈𝒫(ℕ):a∩b⊆a");
    refuted("∀a,b∈𝒫(ℕ):a∪b⊆a");
    proved("∀a∈𝒫(ℕ):a∪∅=a");
}

#[test]
fn counterexample_names_the_rule_variables() {
    let RuleOutcome::Refuted { counterexample } = outcome("∀x∈ℕ:x≠7") else {
        panic!("not refuted");
    };
    assert_eq!(counterexample, "x = 7");
}

#[test]
fn definitions_are_unfolded() {
    let r = report(
        &["Budget≜ℕ", "Money≜Budget"],
        &["Fits≜λ(b,s).s≤b", "Double≜λx.x+x"],
        &[
            "∀b∈Money:Fits(b,b)",
            "∀b,s∈Money:Fits(b,s)",
            "∀x∈Money:Double(Double(x))=4*x",
        ],
    );
    assert_eq!(r.rules[0].outcome, RuleOutcome::Proved);
    assert!(matches!(r.rules[1].outcome, RuleOutcome::Refuted { .. }));
    assert_eq!(r.rules[2].outcome, RuleOutcome::Proved);
    assert!(!r.all_proved());
}

#[test]
fn substitution_does_not_capture() {
    // The argument `y` must not be captured by the definition's own `∃y`.
    let r = report(&[], &["HasBigger≜λx.∃y∈ℕ:y>x"], &["∀y∈ℕ:HasBigger(y)"]);
    assert_eq!(r.rules[0].outcome, RuleOutcome::Proved);
}

#[test]
fn out_of_fragment_is_unknown_never_proved() {
    for (rule, why) in [
        ("x≤x", "not bound"),
        ("∀x:x≤x", "without a domain"),
        ("∀x∈Foo:⊤", "unknown type"),
        ("∀x∈ℕ:P(x)", "no ⟦Λ⟧ definition"),
        ("∀x∈ℕ:x/1=x", "unsupported syntax"),
        ("∀x∈ℤ:x%2=x%2", "'%'"),
        ("∀x∈ℕ:x%0=x%0", "'%'"),
        ("□(⊤)", "temporal"),
        ("∀a,b,c∈ℕ:a<b<c", "chained"),
        ("∀x∈ℕ:x+1", "non-boolean"),
        ("∀p∈𝔹:p≤p", "non-number"),
        // A provable prefix must not stand in for the whole rule.
        ("∀x∈ℕ:x≤x ⊕ ⊤", "unsupported syntax"),
        ("∀x∈ℕ:x≤x)", "unsupported syntax"),
        ("∀x∈ℕ:x≤x∧", "unsupported syntax"),
        ("", "unsupported syntax"),
    ] {
        unknown(outcome(rule), why);
    }
}

#[test]
fn bad_definitions_are_unknown() {
    let cases: [(&[&str], &[&str], &str, &str); 7] = [
        (&[], &["f≜λx.f(x)"], "∀x∈ℕ:f(x)=f(x)", "recursive"),
        (&[], &["f≜λx.g(x)", "g≜λx.f(x)"], "∀x∈ℕ:f(x)=0", "recursive"),
        (&[], &["f≜λx.⊤", "f≜λx.⊥"], "∀x∈ℕ:f(x)", "more than once"),
        (&[], &["f≜λx.x≤y"], "∀x,y∈ℕ:f(x)", "not bound"),
        (&[], &["f≜λ(x:ℕ).x≥0"], "∀x∈ℤ:f(x)", "declared type"),
        (&["T≜T"], &[], "∀x∈T:⊤", "itself"),
        // A document's own definition hides the built-in name.
        (&["Real≜{A,B}"], &[], "∀x∈Real:x=x", "outside the fragment"),
    ];
    for (types, functions, rule, why) in cases {
        unknown(
            report(types, functions, &[rule]).rules.remove(0).outcome,
            why,
        );
    }
}

#[test]
fn hostile_rules_are_bounded() {
    let start = Instant::now();
    let deep = format!("∀x∈ℕ:{}x=x{}", "(".repeat(900), ")".repeat(900));
    unknown(outcome(&deep), "nested deeper");
    unknown(outcome(&format!("{}⊤", "¬".repeat(1_900))), "nested deeper");
    let long = format!("∀x∈ℕ:x=x{}", "+x".repeat(900));
    unknown(outcome(&long), "chain longer");
    // f29 unfolds to 2^30 terms.
    let doubling: Vec<String> = (0..30)
        .map(|i| match i {
            0 => "f0≜λx.x+x".to_string(),
            _ => format!("f{i}≜λx.f{0}(x)+f{0}(x)", i - 1),
        })
        .collect();
    let functions: Vec<&str> = doubling.iter().map(String::as_str).collect();
    let r = report(&[], &functions, &["∀x∈ℕ:f29(x)≥0"]);
    unknown(r.rules[0].outcome.clone(), "too large");
    assert!(start.elapsed() < Duration::from_secs(5));
}

#[test]
fn an_exhausted_budget_is_unknown() {
    let mut report = report(&[], &[], &["∀x∈ℕ:x≥0"]);
    assert!(report.all_proved());
    report.rules.clear();
    // Nothing checked is not "all proved".
    assert!(!report.all_proved());

    let query = encode::negated_query(
        &syntax::parse_rule("∀x∈ℕ:x≥0").unwrap(),
        &encode::Definitions::default(),
    );
    assert!(query.is_ok());
    let (o, _) = verify_rule("∀x∈ℕ:x≥0", &encode::Definitions::default(), Duration::ZERO);
    unknown(o, "budget");
}

#[test]
fn set_counterexamples_show_only_the_rule_variables() {
    let RuleOutcome::Refuted { counterexample } = outcome("∀a,b∈𝒫(ℕ):a⊆b∨b⊆a")
    else {
        panic!("expected a refutation");
    };
    assert!(counterexample.starts_with("a = "), "{counterexample}");
    assert!(!counterexample.contains('{'), "{counterexample}");
}
