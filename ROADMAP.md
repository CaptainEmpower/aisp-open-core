# AISP Open Core — Roadmap

This roadmap follows the June 2026 architecture and scientific review of the repository.
It is organized around one principle: **every claim the project makes must be backed by
runnable, reproducible evidence in this repository.**

Work items carry stable IDs (`R-xx`) so commits and PRs can reference them
(e.g. `Fixes R-03`). When GitHub Issues are enabled for this repository, each open
item should be filed as an issue 1:1 and linked back here.

---

## Current state (review summary, 2026-06)

**Working today**

- Pest-based, Unicode-aware parser with format detection and a canonical AST
  (`core/crates/aisp-core/src/parser/`)
- Structural validator with tiered heuristic scoring
- 1,044 passing unit tests
- npm/WASM validator package (`tools/validator/`)
- Substantial ADR trail (30+ records)

**Broken or unsubstantiated today**

- Building requires system Z3 headers (`z3-sys` fails with `z3.h not found`
  otherwise) — this is intentional (proving is on by default) but undocumented
- End-to-end validation suite fails 8/11 tests — the validator rejects its own fixtures
- npm validator test harness cannot locate its tests
- `reference_validator` "verification" returns hardcoded `true` results
  (acknowledged in `docs/research/soundness_completeness_analysis.md`)
- Headline numbers (40–65% NL ambiguity, <2% AISP ambiguity, 97× pipeline
  improvement, +22% SWE-bench) have no supporting artifacts or citations in the repo
- Committed `.rlib` binaries; merge-conflict markers committed in
  `docs/examples/reference.md`; `WORKSPACE.md` describes a nonexistent layout
- No CI

---

## Phase 0 — Make the repository trustworthy

Small, mechanical, high-leverage. Each item is a focused PR.

| ID | Item | Acceptance criteria | Status |
|----|------|---------------------|--------|
| R-01 | Repo hygiene: remove committed `.rlib` binaries, resolve committed merge-conflict markers in `docs/examples/reference.md`, fix `WORKSPACE.md` drift | `git ls-files` contains no `.rlib`; no `<<<<<<<` markers in tracked files; WORKSPACE.md commands run as written | PR #3 |
| R-02 | Z3 build prerequisite: Z3 proving **stays in default features** (maintainer decision, 2026-06-12 — proving is core; PR #5 closed); document the system Z3 requirement (`libz3-dev` / `brew install z3`) prominently | README/WORKSPACE document the prerequisite; CI provisions Z3 on every job; a checkout with Z3 installed builds and tests green | Planned |
| R-03 | Fix npm validator test harness (`npm test` cannot resolve `test/`) | `npm test` discovers and runs tests with non-zero pass count | PR #4 |
| R-04 | Add CI: Rust (Z3 provisioned on all jobs), fmt/clippy, npm validator | Workflow green on default branch; runs on all PRs | Done — see `.github/workflows/ci.yml`; also runs the feature-gated suites, the known-answer corpus and `cargo audit` |
| R-05 | Fix end-to-end validation suite (8/11 failing at `end_to_end_validation.rs:94`) by fixing the actual cause, not the assertions | All 11 e2e tests pass with the root cause documented in the PR | Done — one test is still ignored (#18) |

## Phase 1 — Honest claims

The README and reference docs must not state what the repository cannot demonstrate.

| ID | Item | Acceptance criteria | Status |
|----|------|---------------------|--------|
| R-06 | Rewrite README/reference claims: present 40–65%, <2%, 97×, and +22% SWE-bench as hypotheses under validation or remove them; remove "mathematically proven" language; clarify the Harvard badge refers to an ALM capstone | No quantitative claim in README/docs without a linked artifact (data, harness, or citation) | Planned |
| R-07 | Reconcile contradictory research docs: `VERIFICATION_SUCCESS_REPORT.md` ("MATHEMATICALLY PROVEN") vs `soundness_completeness_analysis.md` ("DO NOT RELY ON CURRENT VERIFICATION RESULTS") — keep the accurate one, retract or annotate the other | A single, consistent statement of verification status in `docs/research/` | Done — the reports in `docs/research/` that overstate it carry a retraction notice, as do the validation reports in `core/`. The ADRs in `core/docs/adr/` are kept as written, with a notice in their index |
| R-08 | Replace hardcoded results in `reference_validator/feature_verification.rs` with real checks or explicit `NotImplemented` status | No verification path returns `smt_verified: true` from a constant | Done — the reference validator is removed; every verdict comes from Z3 (`rule_verification`) |

## Phase 2 — Engineering consolidation

| ID | Item | Acceptance criteria | Status |
|----|------|---------------------|--------|
| R-09 | Consolidate duplicate pipelines: `semantic/pipeline/` vs `semantic/verification_pipeline/` | One pipeline, with the other removed or merged; callers updated | Done — both pipelines are removed. They never affected a verdict |
| R-10 | Isolate research modules (`anti_drift`, `ghost_intent_search`, `pocket_architecture`, temporal stubs, etc.) into an `experimental` module or feature flag, clearly marked unsupported | Core build/test does not depend on experimental modules; README distinguishes supported vs experimental surface | Done — the research modules are removed rather than isolated: nothing used them, and several reported proofs that were never made. They remain in the git history before 0.2.0 |
| R-11 | Replace `panic!()` in parser/validator paths with `Result`-based errors | No `panic!` reachable from public parse/validate APIs; fuzz/property tests confirm | Done — no `panic!`, `unwrap` or `expect` is left outside tests; `tests/hostile_inputs.rs` parses random notation. Statements are modelled by one parser (`parser/model.rs`) or kept as text with a warning, never given a guessed structure (#14) |
| R-12 | Consolidate the 15 per-module `types.rs` files into a coherent shared type hierarchy; reduce the 337 build warnings | Warning count ratcheted down in CI; shared error/result types | In progress — `cargo clippy --workspace --all-targets -- -D warnings` now passes. All `dead_code`, `unused_imports`, `unused_assignments`, and rustc semantic lints (`deprecated`, `unexpected_cfgs`, `ambiguous_glob_reexports`, `unstable_name_collisions`, `non_camel_case_types`) were fixed at the source; the remaining pervasive clippy **style/design** lints are explicitly allowed in `[workspace.lints.clippy]` pending source cleanup. Remaining: rewrite the allowed style lints and consolidate the `types.rs` files |
| R-13 | Deduplicate the five overlapping `formal_verification_*` test files into one suite | Single formal-verification test entry point; no redundant suites | Done — ten suites gated behind nonexistent `*-deprecated` features removed; `property_testing_formal` restored to current APIs. Consolidated the overlapping integration suites (`formal_integration_simple`, `simple_integration`, `working_integration`) into two SRP-aligned entry points — `formal_verification_integration` (formal/Z3 path) and `validation_pipeline_integration` (parser→validator pipeline) — deduplicating identical scenarios with zero coverage loss; `satisfiability_integration` and `integration_comprehensive` kept as distinct suites |
| R-21 | Complete (or honestly retire) the stubbed verification subsystems surfaced by the dead-code audit. Every struct/field/method carrying `#[allow(dead_code)] // TODO(R-06/R-07)` marks machinery that is constructed but never exercised (e.g. concurrent-process discovery returns empty, proof/Z3 components stored but never invoked, the behavioral assessment still uses a legacy string model). These markers make the "not yet implemented" status explicit instead of deleting the scaffolding or faking capability | No `TODO(R-06/R-07)` marker remains without either a real implementation that exercises the field/method or its removal; `cargo clippy -- -D warnings` stays green | Done — retired: the stubbed subsystems are removed (#10–#13, #15–#17) |

## Phase 3 — Formal verification done right

Scoped to what is actually decidable, with soundness before breadth.
The phased plan in `docs/research/soundness_completeness_analysis.md` is the reference.

| ID | Item | Acceptance criteria | Status |
|----|------|---------------------|--------|
| R-14 | Define the decidable fragment of AISP that will be verified (syntax, basic types, bounded arithmetic); document exclusions (self-reference, recursive optimization) | Written fragment definition in `docs/research/` | Done for `⟦Γ⟧` rules — see "The formal level" in the README |
| R-15 | Implement real SMT verification for the fragment: properties proven as **validity** (UNSAT of negation), never satisfiability presented as proof | Each verified property has a Z3 query checked into the repo with expected UNSAT result; CI runs them under the z3 feature | Done for `⟦Γ⟧` rules (#33, #34) — `aisp-core/src/rule_verification`, checked in CI against `evidence/camel-lemmas` and against direct evaluation of random rules. The modules with placeholder proofs are removed |
| R-16 | Resource bounds: timeouts and memory limits on all solver calls; `Unknown` is a first-class result | No unbounded solver invocation; timeout paths tested | Done — every query has time and size limits, and Z3 a memory limit of 1 GB |

## Phase 4 — Empirical validation (science)

The path from "interesting hypothesis" to "peer-reviewed result".

| ID | Item | Acceptance criteria | Status |
|----|------|---------------------|--------|
| R-17 | Operationalize "ambiguity" as a measurable quantity: cross-model output agreement across k models × n samples per spec, NL vs AISP | Published harness + raw data in repo; replaces the unsourced 40–65% → <2% claim | Planned |
| R-18 | Preregistered benchmark: AISP vs natural language vs structured baselines (JSON schema, pseudo-code per Mishra et al. EMNLP 2023) on SWE-Bench Verified, ≥3 model families, fixed decoding params, significance tests | Public harness, logs, and analysis notebook; replaces the unverifiable +22% claim | Planned |
| R-19 | Pipeline compounding experiment: real 5- and 10-step agent chains with prose vs AISP handoffs, measured end-task success | Published results replace the theoretical (0.62)ⁿ vs (0.98)ⁿ table | Planned |
| R-20 | Write up and submit: arXiv preprint → workshop/conference (LLM-agents workshop, or RE/ICSE for the spec-language angle) | Preprint linked from README; submission made | Planned |

---

## Stub / TODO audit (2026-06)

> **Closed out in 0.2.0:** the modules behind #10–#13 and #15–#17 are removed, and δ
> is now computed from the document. The parser guesses are gone too (#14). #18 remains.

A sweep of `simplified` / `placeholder` / `for now` / `TODO` markers, plus the
dead-code audit, was grouped into GitHub tracking issues by subsystem and mapped
to the roadmap items above.

| Issue | Subsystem | Roadmap |
|-------|-----------|---------|
| [#10](https://github.com/CaptainEmpower/aisp-open-core/issues/10) | Concurrent & protocol behavior analysis is stubbed | R-21 |
| [#11](https://github.com/CaptainEmpower/aisp-open-core/issues/11) | Formal proof engine & proof search are placeholder | R-21 → R-15 |
| [#12](https://github.com/CaptainEmpower/aisp-open-core/issues/12) | SMT/Z3 verification incomplete (stubs presented as `Proven`) | R-15, R-16 |
| [#13](https://github.com/CaptainEmpower/aisp-open-core/issues/13) | Performance & resource verification return placeholders | R-21 |
| [#14](https://github.com/CaptainEmpower/aisp-open-core/issues/14) | Parser simplifications & placeholder recovery blocks | R-11 |
| [#15](https://github.com/CaptainEmpower/aisp-open-core/issues/15) | Experimental research modules stubbed / unsupported | R-10 |
| [#16](https://github.com/CaptainEmpower/aisp-open-core/issues/16) | Reference validator & tri-vector return placeholder results | R-08 |
| [#17](https://github.com/CaptainEmpower/aisp-open-core/issues/17) | Semantic verification pipeline simplifications | R-21 (R-09) |
| [#18](https://github.com/CaptainEmpower/aisp-open-core/issues/18) | Known-failing & unwired tests | R-13, R-05 |

---

## Relevant prior work

- Mishra et al., *Prompting with Pseudo-Code Instructions*, EMNLP 2023 — structured prompts can outperform NL (supports the premise)
- Sclar et al., *FormatSpread*, ICLR 2024 — LLMs are highly format-sensitive and effects correlate weakly across models (contradicts "identical interpretation"; motivates R-17)
- Tam et al., *Let Me Speak Freely?*, 2024 — strict format constraints can degrade reasoning (must be measured, not assumed; motivates R-18)
- Cemri et al., *Why Do Multi-Agent LLM Systems Fail?*, 2025 — empirical failure taxonomy for agent pipelines (motivates R-19)

## Sequencing

```
Phase 0 (R-01..R-05)  →  unblocks everything; do first, in parallel PRs
Phase 1 (R-06..R-08)  →  requires no new experiments, only honesty
Phase 2 (R-09..R-13)  →  background refactoring, can interleave
Phase 3 (R-14..R-16)  →  after R-04/R-08; needs green CI with Z3 provisioned
Phase 4 (R-17..R-20)  →  independent of Rust work; can start any time
```
