//! Known-answer regression test (#33, #34): every lemma in
//! `evidence/camel-lemmas` must get the verdict its manifest gives.
#![cfg(feature = "z3-verification")]

use aisp_core::validator::{AispValidator, ValidationConfig};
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

        let result = validator.validate(&source);
        assert!(
            result.parse_errors.is_empty(),
            "{id}: {:?}",
            result.parse_errors
        );
        let report = result.rule_verification.unwrap();
        let verdict = if report.refuted() > 0 {
            "refuted"
        } else if report.all_proved() {
            "proved"
        } else {
            "none"
        };
        assert_eq!(verdict, expected, "{id}: {report:?}");
        assert_eq!(result.valid, expected == "proved", "{id} (validator)");
        checked += 1;
    }
    assert!(checked >= 18, "only {checked} lemmas checked");
}
