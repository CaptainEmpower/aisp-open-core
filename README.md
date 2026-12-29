# AISP Parser & Verifier

**A Rust implementation that parses [AISP](#reference) documents and checks their `⟦Γ⟧` rules with the Z3 SMT solver.**

[![License: MIT OR Apache-2.0](https://img.shields.io/badge/License-MIT%20OR%20Apache--2.0-yellow.svg)](#license)
[![Built with Rust](https://img.shields.io/badge/Built%20with-Rust-orange.svg)](https://www.rust-lang.org/)
[![Z3](https://img.shields.io/badge/Verification-Z3-blue.svg)](https://github.com/Z3Prover/z3)

This project provides two things the AISP language did not have on its own:

1. **A parser** — a spec-driven parser that turns raw AISP source text into a typed Abstract Syntax Tree.
2. **A verifier / proof engine** — a pipeline that sends each `⟦Γ⟧` rule to the [Z3 SMT solver](https://github.com/Z3Prover/z3) and reports it as proved, refuted with a counterexample, or undecided.

Our work **builds on** the original AISP specification (see [Reference](#reference)) — the language design and notation are taken from there. Everything in this repository is the *tooling* around that language: the parser and the verifier.

---

## Reference

This implementation is based on the **AISP (AI Symbolic Protocol)** specification by Bradley Ross.

- **Upstream specification & origin:** [`aisp-open-core`](https://github.com/bar181/aisp-open-core) — the AISP 5.1 language design, notation, and rationale.

The upstream project defines *what* AISP is. This repository implements *how* to parse and verify it. For the language itself — symbols, block structure, semantics — consult the upstream specification. The notes below describe only the parser and verifier built here.

---

## What This Repository Implements

### The Parser

`aisp-core` contains a from-scratch, spec-driven parser (`core/crates/aisp-core/src/parser`) that:

- Tokenizes and parses the full AISP block structure (`⟦Ω⟧`, `⟦Σ⟧`, `⟦Γ⟧`, `⟦Λ⟧`, `⟦Χ⟧`, `⟦Ε⟧`).
- Builds a typed Abstract Syntax Tree (`ast/`) preserving definitions, rules, function signatures, and evidence blocks.
- Handles AISP's mathematical/Unicode notation (quantifiers, lambdas, tuples, type operators) with Unicode normalization.
- Reports precise, source-located parse errors.

### The Verifier / Proof Engine

The verifier runs on the parsed AST, at one of these levels:

| Level | What it checks |
|-------|----------------|
| **Syntax** | The whole document is well-formed notation |
| **Semantic** | Syntax, plus a semantic density of at least 0.20 (Bronze) |
| **Formal** | Semantic, plus a Z3 verdict on every `⟦Γ⟧` rule |

A document that cannot be parsed in full is invalid at every level, because the
unread part was never checked. Each error is reported at its line and column, and
`--allow-partial` accepts the rest of the document; the formal level rejects it
regardless.

The parser reads the notation of the whole [AISP 5.1 specification](docs/user-guides/AI_GUIDE.md).
Statements with one clear reading are also *modelled*, as a tree with the
precedence the specification gives: rules, function bodies, and record, tuple,
function, union, set and refinement types. The rest is checked for form only, such
as `a<b<c`, `ℝ[0,1]`, `ℝ⁷⁶⁸:semantic` or `let … in …`. Blocks such as `⟦Θ⟧` and `⟦ℭ⟧`
are read, but what they state is not checked. A warning says so in both cases, and a
document that relies on them never counts as formally verified. A definition being
modelled does not mean that the prover knows it: see the fragment below.

#### The formal level

Each rule is negated and given to Z3. `unsat` means **proved**, `sat` means
**refuted** (with a counterexample), and anything else is **unknown**. A document
is valid at this level only if it parsed completely, has at least one rule, every rule
was proved, and nothing outside `⟦Γ⟧` makes claims that were not checked. That
includes invariants in `⟦Ω⟧`, such as `∀D∈AISP:Ambig(D)<0.02`, and `⊢` claims in `⟦Ε⟧`:
only definitions such as `name≜…`, and `⊢ND∧CAT∧ΠΣ∧μ`, which names the logics a
document assumes, are not claims. A definition takes the rest of its statement:
`a≜b∧c` defines `a` as `b∧c` and claims nothing.

The supported fragment is quantified linear and simple non-linear arithmetic over
`ℕ ℤ ℝ`, `= ≡ ≠ ≢ < ≤ > ≥`, booleans, sets of those (`∪ ∩ ∈ ∉ ⊆ ∅ 𝒫`), and symbols defined in
`⟦Λ⟧` or aliased in `⟦Σ⟧`. `⇒` and `⇔` cannot be mixed without parentheses. Rules using temporal operators, undefined predicates,
division, record, enum or refinement types, or `if … then … else` are reported as
unknown, never as proved. Subtraction on `ℕ` is integer subtraction (`2-3` is `-1`,
not `0`), so check that this is the meaning you intend. Each rule has a time limit, which
Z3 enforces itself and can overrun by several seconds or more on some non-linear
rules, such as `(x*x)%4`, and on constants thousands of digits long. The CLI
limits Z3 to 1 GB of memory; a rule that needs more is unknown. The library leaves the
limit, which holds for a whole process, to the application: call
`rule_verification::limit_solver_memory`.

[`evidence/camel-lemmas`](evidence/camel-lemmas/README.md) holds lemmas with known
answers, and CI requires the right verdict on all of them.

#### Quality tiers

The tier comes from the semantic density δ = 0.4 × (required blocks present ÷ 5) +
0.6 × (binding operators ÷ 20, at most 1), the formula of the npm validator in
[`tools/validator`](tools/validator) and of
[`evidence/rosetta-stone`](evidence/rosetta-stone/analysis.md). It measures how formal
a document looks, **not whether it is true or consistent**: a document whose rules
contradict each other can be Platinum. Only the formal level checks the rules.

`pure_density` is the share of symbols among the tokens, which is how the specification
defines δ. It is in the JSON output but does not set the tier, because the specification itself
would score below 0.20 on it.

---

## Build From Source

This workspace builds with **Z3 theorem proving enabled by default** — formal
verification is core to this tooling, so the [Z3 SMT solver](https://github.com/Z3Prover/z3)
is a required build prerequisite:

```bash
# Debian/Ubuntu
sudo apt-get install libz3-dev z3

# macOS
brew install z3

# Then build and test
cargo build --workspace
cargo test --workspace
```

If the build fails with `fatal error: 'z3.h' file not found`, the Z3
development headers are missing — install them as above.

> Parsing-only use cases that don't need formal verification can build the
> `aisp-core` crate with `--no-default-features --features minimal` to skip the
> Z3 dependency.

---

## CLI Usage

The `aisp-cli` crate exposes the parser and verifier as a command-line tool:

```bash
# Validate one or more AISP documents (parse + verify)
cargo run -p aisp-cli -- validate path/to/spec.aisp

# Fast syntax-only check (parser only)
cargo run -p aisp-cli -- check path/to/spec.aisp

# Validate one document with detailed output
cargo run -p aisp-cli -- analyze path/to/spec.aisp

# Prove or refute every ⟦Γ⟧ rule with Z3 (exit status 1 unless all are proved)
cargo run -p aisp-cli -- -l formal path/to/spec.aisp

# List the validation levels described above
cargo run -p aisp-cli -- levels
```

Output is available in human-readable, JSON, detailed, and minimal formats for
both interactive use and CI integration.

---

## Library Usage

`aisp-core` can be used directly from Rust to parse and verify documents
programmatically:

```rust
use aisp_core::validator::{AispValidator, ValidationConfig};

let validator = AispValidator::with_config(ValidationConfig {
    enable_formal_verification: true,
    ..ValidationConfig::default()
});
let result = validator.validate(&source);
println!("{} {:?}", result.valid, result.rule_verification);
```

## Repository Layout

| Path | Contents |
|------|----------|
| `core/crates/aisp-core` | The parser and verifier |
| `core/crates/aisp-cli` | Command-line interface |
| `archive/aisp-rust` | Archived snapshot of the original `aisp` crate (excluded from the workspace) |
| `docs/` | Architecture, development, and research notes |
| `evidence/` | Comparative analyses and test artifacts |

---

## License

This repository is licensed under **MIT OR Apache-2.0**, at your option (see
[`LICENSE`](LICENSE) for MIT and [`LICENSE-APACHE`](LICENSE-APACHE) for Apache-2.0).

The AISP language specification it implements is the work of Bradley Ross; see
the [upstream reference](#reference) for the specification's own terms and
attribution.

## Citation

If you reference this tooling, please also cite the original AISP specification:

```bibtex
@misc{ross2026aisp,
  author = {Ross, Bradley},
  title = {AISP: AI Symbolic Protocol},
  year = {2026},
  publisher = {GitHub},
  howpublished = {\url{https://github.com/bar181/aisp-open-core}}
}
```
