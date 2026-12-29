//! Known-answer regression test (#33, #34): every lemma in
//! `evidence/camel-lemmas` must get the verdict its manifest gives, through both
//! `FormalVerifier` and the validator.
#![cfg(feature = "z3-verification")]

use aisp_core::{
    formal_verification::{FailureReason, FormalVerifier, VerificationStatus},
    parser::robust_parser::AispParser,
    validator::{AispValidator, ValidationConfig},
};
use std::path::Path;

#[test]
fn every_lemma_gets_its_known_verdict() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../evidence/camel-lemmas/lemmas");
    let manifest = std::fs::read_to_string(dir.join("MANIFEST.tsv")).expect("corpus manifest");
    let mut config = ValidationConfig::default();
    config.enable_formal_verification = true;
    let validator = AispValidator::with_config(config);

    let mut checked = 0;
    for line in manifest
        .lines()
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
    {
        let mut columns = line.split('\t');
        let id = columns.next().unwrap();
        let expected = columns.next().expect("expected verdict");
        let source = std::fs::read_to_string(dir.join(format!("{id}.aisp"))).unwrap();

        let parsed = AispParser::new(source.clone()).parse(&source);
        assert!(parsed.errors.is_empty(), "{id}: {:?}", parsed.errors);
        let result = FormalVerifier::new()
            .verify(&parsed.document.unwrap())
            .unwrap();
        let verdict = match &result.status {
            VerificationStatus::Verified if result.statistics.properties_checked > 0 => "proved",
            VerificationStatus::Failed(failures)
                if failures
                    .iter()
                    .any(|f| matches!(f.reason, FailureReason::Counterexample(_))) =>
            {
                "refuted"
            }
            _ => "none",
        };
        assert_eq!(verdict, expected, "{id}: {:?}", result.status);

        let validation = validator.validate(&source);
        assert_eq!(validation.valid, expected == "proved", "{id} (validator)");
        checked += 1;
    }
    assert!(checked >= 18, "only {checked} lemmas checked");
}
