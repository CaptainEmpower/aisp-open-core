//! End-to-end tests of the `aisp-cli` binary.

use assert_cmd::Command;
use predicates::prelude::*;
use predicates::str::contains;
use std::path::PathBuf;

fn cli() -> Command {
    Command::cargo_bin("aisp-cli").unwrap()
}

fn lemma(id: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../../evidence/camel-lemmas/lemmas")
        .join(format!("{id}.aisp"))
}

/// Runs at the formal level and returns (exit success, JSON on stdout).
fn formal(id: &str) -> (bool, serde_json::Value) {
    let output = cli()
        .args(["-l", "formal", "-f", "json"])
        .arg(lemma(id))
        .output()
        .unwrap();
    // The whole of stdout must be JSON.
    let json = serde_json::from_slice(&output.stdout).expect("stdout is JSON");
    (output.status.success(), json)
}

#[test]
fn a_true_rule_passes_the_formal_level() {
    let (ok, json) = formal("C4-needs-lambda");
    assert!(ok);
    assert_eq!(json["valid"], true);
    assert_eq!(json["formal_verification"]["status"], "AllVerified");
    assert_eq!(json["formal_verification"]["properties_proven"], 1);
}

#[test]
fn a_false_rule_fails_the_formal_level_with_a_counterexample() {
    let (ok, json) = formal("C1-contradiction");
    assert!(!ok);
    assert_eq!(json["valid"], false);
    assert_eq!(json["tier"], "Reject");
    let formal = &json["formal_verification"];
    assert_eq!(formal["status"], "Refuted");
    assert_eq!(formal["properties_proven"], 0);
    assert_eq!(formal["rules"][0]["outcome"], "refuted");
    assert!(formal["rules"][0]["detail"]
        .as_str()
        .unwrap()
        .starts_with("x = "));
}

#[test]
fn the_formal_verification_flag_is_not_ignored() {
    cli()
        .arg("--formal-verification")
        .arg(lemma("C1-contradiction"))
        .assert()
        .failure()
        .stdout(contains("Refuted"));
}

#[test]
fn commands_do_not_succeed_without_doing_their_work() {
    // No files is not "all files valid".
    cli().arg("validate").assert().failure();
    cli().arg("check").assert().failure();
    // The formatter does not exist yet.
    cli()
        .arg("format")
        .arg(lemma("C2-tautology"))
        .assert()
        .failure()
        .stderr(contains("not implemented"));
}

#[test]
fn analyze_prints_its_analysis() {
    cli()
        .arg("analyze")
        .arg(lemma("C2-tautology"))
        .assert()
        .success()
        .stdout(contains("Quality:"));
    cli()
        .args(["-l", "formal", "analyze"])
        .arg(lemma("C1-contradiction"))
        .assert()
        .failure();
}

#[test]
fn a_rule_is_printed_on_one_line() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("forged.aisp");
    let source = std::fs::read_to_string(lemma("C2-tautology")).unwrap();
    std::fs::write(&file, source.replace("∀x∈ℕ:", "∀x∈ℕ:x<x∧\n    ✓≡✓∧")).unwrap();
    cli()
        .args(["-l", "formal"])
        .arg(&file)
        .assert()
        .failure()
        .stdout(contains("x<x∧ ✓≡✓∧"));
}

#[test]
fn minimal_output_file_lists_every_document() {
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("out.txt");
    cli()
        .args(["-f", "minimal", "-o"])
        .arg(&out)
        .arg(lemma("C1-contradiction"))
        .arg(lemma("C2-tautology"))
        .assert()
        .success();
    assert_eq!(std::fs::read_to_string(out).unwrap().lines().count(), 2);
}

#[test]
fn a_partly_parsed_document_fails_unless_allowed() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("partial.aisp");
    let source = std::fs::read_to_string(lemma("C2-tautology")).unwrap();
    std::fs::write(&file, source.replace("∀x∈ℕ:", "∀x∈:")).unwrap();

    cli()
        .arg(&file)
        .assert()
        .failure()
        .stdout(contains("could not be parsed"));
    cli().arg("check").arg(&file).assert().failure();
    cli().arg("--allow-partial").arg(&file).assert().success();
    cli()
        .args(["--allow-partial", "-l", "formal"])
        .arg(&file)
        .assert()
        .failure();
}

/// Every rule holds, but the document claims more than its rules.
#[test]
fn unchecked_claims_are_not_reported_as_all_verified() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("claim.aisp");
    let source = std::fs::read_to_string(lemma("C2-tautology")).unwrap();
    std::fs::write(&file, format!("{source}⟦Θ:Proofs⟧{{\n  0≡1\n}}\n")).unwrap();
    cli()
        .args(["-l", "formal", "-f", "json"])
        .arg(&file)
        .assert()
        .failure()
        .stdout(contains("Incomplete").and(contains("AllVerified").not()));
}

/// `--formal-verification` is the formal level, whatever level is given with it.
#[test]
fn formal_verification_requires_the_density_too() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("sparse.aisp");
    std::fs::write(&file, "𝔸5.1.t@2026-01-01\n⟦Γ:Rules⟧{\n  ∀x∈ℕ:x≥0\n}\n").unwrap();
    cli().args(["-l", "syntax"]).arg(&file).assert().success();
    for args in [
        &["-l", "formal"][..],
        &["-l", "syntax", "--formal-verification"],
    ] {
        cli()
            .args(args)
            .arg(&file)
            .assert()
            .failure()
            .stdout(contains("density"));
    }
    cli()
        .args(["-l", "syntax", "-f", "json"])
        .arg(&file)
        .assert()
        .success()
        .stdout(contains("pure_density"));
}
