use super::*;
use crate::ast::canonical::{
    DocumentHeader, DocumentMetadata, FunctionsBlock, MetaBlock, RulesBlock, TypesBlock,
};

fn report(types: &[&str], functions: &[&str], rules: &[&str]) -> RuleVerificationReport {
    let document = document(types, functions, rules);
    verify_rules(&document, Duration::from_secs(10), Duration::from_secs(60))
}

fn document(types: &[&str], functions: &[&str], rules: &[&str]) -> CanonicalAispDocument {
    let own = |xs: &[&str]| xs.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    CanonicalAispDocument {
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
    }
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
        // The specification does not order ⇒ and ⇔ as is usual.
        ("∀p,q∈𝔹:p⇒q↔q", "add parentheses"),
        ("∀p,q∈𝔹:p⇔q⇒q", "add parentheses"),
        ("∀p,q∈𝔹:p⇔q⇔q", "add parentheses"),
        // A variable hides the type of the same name.
        ("∀Natural∈𝒫(ℤ):∀x∈Natural:x≥0", "is a variable"),
        ("∀Natural∈𝒫(ℤ):∃s∈𝒫(Natural):⊤", "is a variable"),
        // Comments are removed before; what is left is not one.
        ("∀x∈ℕ:x≥0 // x<x", "unsupported syntax"),
        ("∀x∈ℕ:x≥0 # x<x", "unsupported syntax"),
        ("∀x∈ℕ:x≥0 ;; x<x", "unsupported syntax"),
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
    let cases: [(&[&str], &[&str], &str, &str); 17] = [
        (&[], &["f≜λx.f(x)"], "∀x∈ℕ:f(x)=f(x)", "recursive"),
        (&[], &["f≜λx.g(x)", "g≜λx.f(x)"], "∀x∈ℕ:f(x)=0", "recursive"),
        (&[], &["f≜λx.⊤", "f≜λx.⊥"], "∀x∈ℕ:f(x)", "more than once"),
        (&[], &["f≜λx.x≤y"], "∀x,y∈ℕ:f(x)", "not bound"),
        (&[], &["f≜λ(x:ℕ).x≥0"], "∀x∈ℤ:f(x)", "declared type"),
        (&["T≜T"], &[], "∀x∈T:⊤", "itself"),
        // A document's own definition hides the built-in name.
        (&["Real≜{A,B}"], &[], "∀x∈Real:x=x", "outside the fragment"),
        (&["Real≔{A,B}"], &[], "∀x∈Real:x=x", "outside the fragment"),
        // However the second definition is written, it leaves no single meaning.
        (&["T≜ℕ", "T≜ℤ"], &[], "∀x∈T:x≥0", "more than once"),
        (&["T≜ℕ", "T≔ℤ"], &[], "∀x∈T:x≥0", "more than once"),
        (&["T≜ℕ", "T:Type≜ℤ"], &[], "∀x∈T:x≥0", "more than once"),
        (&[], &["f≜λx.⊤", "f≔λx.⊥"], "∀x∈ℕ:f(x)", "more than once"),
        (&[], &["f≜λx.⊤", "f(x)≜⊥"], "∀x∈ℕ:f(x)", "more than once"),
        (&[], &["f≜λ(true).true"], "∀p∈𝔹:f(p)", "cannot bind"),
        (&[], &["true≜⊥"], "true", "redefines 'true'"),
        (
            &["T≜ℕ"],
            &["A≜λT.∀x∈T:x≥0"],
            "∀T∈𝒫(ℤ):A(T)",
            "is a variable",
        ),
        (
            &["T≜ℕ"],
            &["f≜λ(T,x:T).x≥0"],
            "∀x∈ℕ:f(x,x)",
            "is a variable",
        ),
    ];
    for (types, functions, rule, why) in cases {
        unknown(
            report(types, functions, &[rule]).rules.remove(0).outcome,
            why,
        );
    }
}

#[test]
fn a_definition_elsewhere_leaves_no_single_meaning() {
    let mut document = document(&["T≜ℕ"], &["f≜λx.⊤"], &["∀x∈T:⊤", "∀x∈ℕ:⊤", "f(0)"]);
    let raw_entries = ["T≜ℤ", "ℕ≜ℤ", "f≜λx.⊥"].map(String::from).to_vec();
    document.blocks.push(CanonicalAispBlock::Meta(MetaBlock {
        entries: HashMap::new(),
        raw_entries,
        span: None,
    }));
    let report = verify_rules(&document, Duration::from_secs(10), Duration::from_secs(60));
    for rule in report.rules {
        unknown(rule.outcome, "defined outside");
    }
}

#[test]
fn a_long_counterexample_is_cut() {
    let nines = "9".repeat(900);
    match outcome(&format!("∀x∈ℕ:{nines}≥x")) {
        RuleOutcome::Refuted { counterexample } => assert!(counterexample.len() < 300),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_built_in_symbol_cannot_be_redefined() {
    for (definition, rule) in [
        ("true≜⊥", "∀x∈ℕ:true"),
        ("⊤≜⊥", "∀x∈ℕ:⊤"),
        ("∅≜𝒰", "∀x∈ℤ:x∉∅"),
        ("≥≜lt", "∀x∈ℕ:x≥0"),
        ("x,≥≜lt", "∀x∈ℕ:x≥0"),
        (".≜b", "∀x:ℕ.x≥0"),
    ] {
        let report = report(&[definition], &[], &[rule]);
        unknown(report.rules[0].outcome.clone(), "redefines");
    }
}

#[test]
fn a_redefined_symbol_matters_only_where_it_is_used() {
    let report = report(&["𝒫≜b"], &[], &["∀x∈ℕ:x≥0", "∀a∈𝒫(ℕ):a⊆a"]);
    // One use leaves open what the document means by it everywhere.
    for rule in report.rules {
        unknown(rule.outcome, "redefines '𝒫'");
    }
    let mut document = document(&[], &[], &["∀x∈ℕ:x≥0"]);
    document.blocks.push(CanonicalAispBlock::Meta(MetaBlock {
        entries: HashMap::new(),
        raw_entries: vec!["𝒫≜b".to_string()],
        span: None,
    }));
    let report = verify_rules(&document, Duration::from_secs(10), Duration::from_secs(60));
    assert_eq!(report.rules[0].outcome, RuleOutcome::Proved);
}

#[test]
fn a_type_and_a_function_cannot_share_a_name() {
    let report = report(&["f≜ℕ"], &["f≜λ(x).x"], &["f(1)≡1", "∀x∈f:x≥0"]);
    for rule in report.rules {
        unknown(rule.outcome, "more than once");
    }
}

#[test]
fn a_function_with_the_name_of_a_type_hides_it() {
    for function in ["Natural≜Integer", "Natural≜λx.x"] {
        let report = report(&[], &[function], &["∀x∈Natural:x≥0"]);
        unknown(report.rules[0].outcome.clone(), "defined in ⟦Λ⟧");
    }
}

#[test]
fn defined_names_are_found_in_every_form() {
    for (definition, names) in [
        ("f≜λx.x", vec!["f"]),
        ("f(x:ℕ,ℤ)≔x", vec!["f"]),
        ("f(x:ℕ) g≜x", vec!["f", "g"]),
        ("(a,b)≜c", vec!["a", "b"]),
        ("|𝔅|≜1", vec!["𝔅"]),
        ("⟪a,ℕ⟫≜b", vec!["a", "ℕ"]),
        ("⟦ℕ⟧≜b", vec!["ℕ"]),
        ("(\"≜(\",ℕ)≜b", vec!["ℕ"]),
        ("a.ℕ≜b", vec!["a"]),
        ("≥≜b", vec!["≥"]),
        (".≜b", vec!["."]),
        ("T:Type,ℕ:Type≜ℤ", vec!["T", "ℕ"]),
        ("0≡1", vec![]),
    ] {
        assert_eq!(defined_names(definition), names, "{definition}");
    }
}

#[test]
fn membership_in_a_type_or_set_is_checked() {
    refuted("∀x∈ℤ:x∈ℕ");
    refuted("∀x∈ℤ:x∉ℕ");
    refuted("∀x∈ℕ:x∉ℕ");
    proved("∀x∈ℕ:x∈ℤ");
    proved("∀x∈ℕ:x∉∅");
    refuted("∀x∈ℕ:x∈∅");
}

#[test]
fn time_limits_are_applied() {
    // Fermat's theorem for cubes, which the solver does not find.
    let hard = "∀a,b,c∈ℕ:a*a*a+b*b*b≠c*c*c∨a=0∨b=0";
    let document = document(&[], &[], &[hard, hard, hard]);
    let start = Instant::now();
    let limit = Duration::from_secs(1);
    let rules = verify_rules(&document, limit, limit).rules;
    assert!(start.elapsed() < Duration::from_secs(20));
    unknown(rules[0].outcome.clone(), "gave up");
    unknown(rules[2].outcome.clone(), "budget exhausted");
}

#[test]
fn hostile_rules_are_bounded() {
    let start = Instant::now();
    let deep = format!("∀x∈ℕ:{}x=x{}", "(".repeat(900), ")".repeat(900));
    unknown(outcome(&deep), "nested deeper");
    unknown(outcome(&format!("{}⊤", "¬".repeat(1_900))), "nested deeper");
    let long = format!("∀x∈ℕ:x=x{}", "+x".repeat(900));
    unknown(outcome(&long), "chain longer");
    unknown(
        outcome(&format!("∀x∈ℕ:x*{}≡x", "9".repeat(250_000))),
        "digits",
    );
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

#[cfg(feature = "z3-verification")]
#[test]
fn a_memory_limit_is_the_applications_to_set() {
    limit_solver_memory(2048);
    assert_eq!(outcome("0≡0"), RuleOutcome::Proved);
    let limit = z3::get_global_param("memory_max_size");
    assert_eq!(limit.as_deref(), Some("2048"));
}
