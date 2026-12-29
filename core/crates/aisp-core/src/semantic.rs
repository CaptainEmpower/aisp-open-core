//! Semantic density (δ) and the quality tier it earns.
//!
//! δ is the score the npm validator (`tools/validator`) reports, documented in
//! `evidence/rosetta-stone/analysis.md`. It counts blocks and operators: it says
//! how formal a document looks, never whether what it states is true.

use crate::parser::notation;

/// Blocks every complete document has.
const REQUIRED_BLOCKS: [&str; 5] = ["⟦Ω", "⟦Σ", "⟦Γ", "⟦Λ", "⟦Ε"];

/// Definitions, quantifiers, lambdas, implications and set operators.
const BINDING_OPERATORS: &str = "≜≔∀∃λ⇒⇔→↔∈⊆∩∪∅";

/// Number of binding operators that earns the full binding score.
const FULL_BINDING_COUNT: f64 = 20.0;

/// How dense in formal content a document is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Density {
    /// δ: 0.4 × share of the required blocks + 0.6 × binding score.
    pub delta: f64,
    /// Share of the tokens that are in the alphabet 𝔄 of the specification.
    /// It does not affect the tier.
    pub pure_density: f64,
}

impl Density {
    pub fn of(source: &str) -> Self {
        let blocks = REQUIRED_BLOCKS
            .iter()
            .filter(|block| source.contains(**block))
            .count();
        let bindings = source
            .chars()
            .filter(|c| BINDING_OPERATORS.contains(*c))
            .count();
        let block_score = blocks as f64 / REQUIRED_BLOCKS.len() as f64;
        let binding_score = (bindings as f64 / FULL_BINDING_COUNT).min(1.0);
        Self {
            delta: block_score * 0.4 + binding_score * 0.6,
            pure_density: notation::alphabet_share(source),
        }
    }

    pub fn tier(&self) -> QualityTier {
        QualityTier::from_delta(self.delta)
    }
}

/// Quality tier (◊) of a document
#[derive(Debug, Clone, PartialEq, Copy)]
pub enum QualityTier {
    Reject,
    Bronze,
    Silver,
    Gold,
    Platinum,
}

impl QualityTier {
    /// Map a δ (delta) score to its AISP 5.1 spec quality tier (◊), per
    /// AI_GUIDE.md §Tiers — `⌈⌉≜λd.[≥¾↦◊⁺⁺,≥⅗↦◊⁺,≥⅖↦◊,≥⅕↦◊⁻,_↦⊘]`:
    /// ◊⁺⁺ Platinum δ≥0.75; ◊⁺ Gold δ≥0.60; ◊ Silver δ≥0.40; ◊⁻ Bronze δ≥0.20;
    /// ⊘ Reject δ<0.20.
    pub fn from_delta(delta: f64) -> QualityTier {
        match delta {
            d if d >= 0.75 => QualityTier::Platinum,
            d if d >= 0.60 => QualityTier::Gold,
            d if d >= 0.40 => QualityTier::Silver,
            d if d >= 0.20 => QualityTier::Bronze,
            _ => QualityTier::Reject,
        }
    }

    pub fn symbol(&self) -> &str {
        match self {
            QualityTier::Reject => "⊘",
            QualityTier::Bronze => "⚫",
            QualityTier::Silver => "⚪",
            QualityTier::Gold => "🟡",
            QualityTier::Platinum => "⭐",
        }
    }

    pub fn name(&self) -> &str {
        match self {
            QualityTier::Reject => "Reject",
            QualityTier::Bronze => "Bronze",
            QualityTier::Silver => "Silver",
            QualityTier::Gold => "Gold",
            QualityTier::Platinum => "Platinum",
        }
    }

    pub fn value(&self) -> u8 {
        match self {
            QualityTier::Reject => 0,
            QualityTier::Bronze => 1,
            QualityTier::Silver => 2,
            QualityTier::Gold => 3,
            QualityTier::Platinum => 4,
        }
    }
}

#[cfg(test)]
mod tier_tests {
    use super::{Density, QualityTier};

    /// Lock in the AISP 5.1 spec δ-ladder (◊) directly on the mapping function.
    #[test]
    fn from_delta_matches_spec_ladder() {
        // Band interiors.
        assert_eq!(QualityTier::from_delta(0.98), QualityTier::Platinum);
        assert_eq!(QualityTier::from_delta(0.70), QualityTier::Gold);
        assert_eq!(QualityTier::from_delta(0.50), QualityTier::Silver);
        assert_eq!(QualityTier::from_delta(0.30), QualityTier::Bronze);
        assert_eq!(QualityTier::from_delta(0.10), QualityTier::Reject);

        // Inclusive lower boundaries.
        assert_eq!(QualityTier::from_delta(0.75), QualityTier::Platinum);
        assert_eq!(QualityTier::from_delta(0.60), QualityTier::Gold);
        assert_eq!(QualityTier::from_delta(0.40), QualityTier::Silver);
        assert_eq!(QualityTier::from_delta(0.20), QualityTier::Bronze);

        // Just below each boundary drops one tier.
        assert_eq!(QualityTier::from_delta(0.7499), QualityTier::Gold);
        assert_eq!(QualityTier::from_delta(0.5999), QualityTier::Silver);
        assert_eq!(QualityTier::from_delta(0.3999), QualityTier::Bronze);
        assert_eq!(QualityTier::from_delta(0.1999), QualityTier::Reject);

        // Edge values.
        assert_eq!(QualityTier::from_delta(0.0), QualityTier::Reject);
        assert_eq!(QualityTier::from_delta(1.0), QualityTier::Platinum);
    }

    /// The scores `tools/validator` gives these files.
    #[test]
    fn delta_matches_the_npm_validator() {
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../");
        for (file, delta) in [
            ("docs/user-guides/AI_GUIDE.md", 1.0),
            ("evidence/rosetta-stone/minimal.aisp", 0.64),
            ("evidence/rosetta-stone/bronze.aisp", 0.58),
            (
                "tests/fixtures/invalid/minimal_infrastructure_test.aisp",
                0.14,
            ),
        ] {
            let density = Density::of(&std::fs::read_to_string(format!("{root}{file}")).unwrap());
            assert!((density.delta - delta).abs() < 1e-9, "{file}: {density:?}");
        }
    }

    #[test]
    fn pure_density_is_the_share_of_alphabet_tokens() {
        // ∀ x ∈ ℕ : x ≥ 0, where only ∀ and ∈ are in 𝔄. Comments do not count.
        assert_eq!(Density::of("∀x∈ℕ:x≥0 ;; ∀∀").pure_density, 0.25);
        assert_eq!(Density::of("").pure_density, 0.0);
    }
}
