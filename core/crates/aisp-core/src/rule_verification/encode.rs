//! Typed translation of a rule into an SMT-LIB query for its *negation*.
//!
//! Every term carries a static type, so ill-typed or out-of-fragment rules are
//! rejected here instead of being given a meaning the author did not write.

use super::syntax::{BinOp, Expr, Lambda, TypeRef};
use std::collections::HashMap;

/// Largest SMT term built for one rule, in bytes.
const MAX_TERM_BYTES: usize = 256 * 1024;
/// Bound on translation work, so nested `⟦Λ⟧` calls cannot blow up.
const MAX_STEPS: usize = 50_000;
/// Bound on translation recursion, across unfolded definitions.
const MAX_DEPTH: usize = 200;

/// Static types of the fragment. `Nat ⊆ Int ⊆ Real`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Ty {
    Nat,
    Int,
    Real,
    Bool,
    /// Subsets of a base type.
    Set(Base),
    /// `∅` before its element type is known.
    AnySet,
}

/// Element types a set may have.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Base {
    Nat,
    Int,
    Real,
    Bool,
}

impl Base {
    fn sort(self) -> &'static str {
        match self {
            Base::Nat | Base::Int => "Int",
            Base::Real => "Real",
            Base::Bool => "Bool",
        }
    }
}

impl Ty {
    fn sort(self) -> Result<String, String> {
        Ok(match self {
            Ty::Nat | Ty::Int => "Int".to_string(),
            Ty::Real => "Real".to_string(),
            Ty::Bool => "Bool".to_string(),
            Ty::Set(b) => format!("(Array {} Bool)", b.sort()),
            Ty::AnySet => return Err("element type of ∅ is unknown".to_string()),
        })
    }

    fn is_number(self) -> bool {
        matches!(self, Ty::Nat | Ty::Int | Ty::Real)
    }
}

/// A translated term.
#[derive(Debug, Clone)]
struct Term {
    smt: String,
    ty: Ty,
}

/// Definitions a rule may refer to.
#[derive(Debug, Default)]
pub(super) struct Definitions {
    pub types: HashMap<String, Result<TypeRef, String>>,
    pub functions: HashMap<String, Result<Lambda, String>>,
}

/// An SMT-LIB query asserting the negation of a rule.
#[derive(Debug, Clone)]
pub(super) struct Query {
    pub smt: String,
    /// Number of `assert` commands in `smt`.
    #[cfg_attr(not(feature = "z3-verification"), allow(dead_code))]
    pub assertions: usize,
}

type Env = HashMap<String, Term>;

/// Translate `rule` into a query that is unsatisfiable iff the rule is valid.
pub(super) fn negated_query(rule: &Expr, defs: &Definitions) -> Result<Query, String> {
    let mut enc = Encoder {
        defs,
        fresh: 0,
        steps: 0,
        depth: 0,
        unfolding: Vec::new(),
    };
    let mut env = Env::new();
    let mut declarations = String::new();
    let mut assertions = Vec::new();

    // ¬∀x.φ is ∃x.¬φ: outermost universals become free constants, which also
    // makes their values available as a counterexample.
    let mut body = rule;
    while let Expr::Quantified {
        universal: true,
        binders,
        body: inner,
    } = body
    {
        for (name, ty) in binders {
            let (term, range) = enc.bind(name, ty, &env)?;
            declarations.push_str(&format!(
                "(declare-const {} {})\n",
                term.smt,
                term.ty.sort()?
            ));
            assertions.extend(range);
            env.insert(name.clone(), term);
        }
        body = inner;
    }
    let goal = enc.formula(body, &env)?;
    assertions.push(format!("(not {goal})"));

    let count = assertions.len();
    let mut smt = declarations;
    for a in &assertions {
        smt.push_str(&format!("(assert {a})\n"));
    }
    Ok(Query {
        smt,
        assertions: count,
    })
}

struct Encoder<'a> {
    defs: &'a Definitions,
    fresh: usize,
    steps: usize,
    depth: usize,
    /// Definitions being unfolded, to reject recursion.
    unfolding: Vec<String>,
}

impl Encoder<'_> {
    /// Fresh constant for a binder, plus the constraint its type imposes. Names
    /// are unique per query, so substitution cannot capture a variable.
    fn bind(
        &mut self,
        name: &str,
        ty: &TypeRef,
        env: &Env,
    ) -> Result<(Term, Option<String>), String> {
        let ty = self.resolve_in(ty, |n| env.contains_key(n))?;
        let smt = format!("{name}!{}", self.fresh);
        self.fresh += 1;
        let range = match ty {
            Ty::Nat => Some(format!("(>= {smt} 0)")),
            // A subset of ℕ holds no negative element.
            Ty::Set(Base::Nat) => Some(format!(
                "(forall ((e! Int)) (=> (select {smt} e!) (>= e! 0)))"
            )),
            _ => None,
        };
        Ok((Term { smt, ty }, range))
    }

    /// Resolve a type written where some names are variables, which hide types.
    fn resolve_in(&self, ty: &TypeRef, is_variable: impl Fn(&str) -> bool) -> Result<Ty, String> {
        let mut written = ty;
        while let TypeRef::PowerSet(inner) = written {
            written = inner;
        }
        match written {
            TypeRef::Named(name) if is_variable(name) => {
                Err(format!("'{name}' is a variable here, not a type"))
            }
            _ => self.resolve(ty),
        }
    }

    /// Resolve a type through the document's `⟦Σ⟧` aliases.
    fn resolve(&self, ty: &TypeRef) -> Result<Ty, String> {
        self.resolve_alias(ty, &mut Vec::new())
    }

    /// `seen`: the aliases that `ty` was reached through.
    fn resolve_alias<'t>(&'t self, ty: &'t TypeRef, seen: &mut Vec<&'t str>) -> Result<Ty, String> {
        let mut current = ty;
        loop {
            match current {
                TypeRef::PowerSet(inner) => {
                    return match self.resolve_alias(inner, seen)? {
                        Ty::Nat => Ok(Ty::Set(Base::Nat)),
                        Ty::Int => Ok(Ty::Set(Base::Int)),
                        Ty::Real => Ok(Ty::Set(Base::Real)),
                        Ty::Bool => Ok(Ty::Set(Base::Bool)),
                        Ty::Set(_) | Ty::AnySet => {
                            Err("sets of sets are outside the fragment".to_string())
                        }
                    }
                }
                TypeRef::Named(name) => {
                    if let Some(def) = self.defs.types.get(name) {
                        if seen.contains(&name.as_str()) || seen.len() > 64 {
                            return Err(format!("type '{name}' is defined in terms of itself"));
                        }
                        seen.push(name);
                        current = def
                            .as_ref()
                            .map_err(|e| format!("type '{name}' is outside the fragment: {e}"))?;
                        continue;
                    }
                    return match name.as_str() {
                        "ℕ" | "Natural" => Ok(Ty::Nat),
                        "ℤ" | "Integer" => Ok(Ty::Int),
                        "ℝ" | "Real" => Ok(Ty::Real),
                        "𝔹" | "Boolean" => Ok(Ty::Bool),
                        _ => Err(format!("unknown type '{name}'")),
                    };
                }
            }
        }
    }

    fn formula(&mut self, e: &Expr, env: &Env) -> Result<String, String> {
        let t = self.term(e, env)?;
        if t.ty == Ty::Bool {
            Ok(t.smt)
        } else {
            Err("a non-boolean expression is used as a formula".to_string())
        }
    }

    fn term(&mut self, e: &Expr, env: &Env) -> Result<Term, String> {
        self.steps += 1;
        self.depth += 1;
        if self.steps > MAX_STEPS || self.depth > MAX_DEPTH {
            return Err("rule is too large once its definitions are unfolded".to_string());
        }
        let t = self.term_inner(e, env)?;
        self.depth -= 1;
        if t.smt.len() > MAX_TERM_BYTES {
            return Err("rule is too large once its definitions are unfolded".to_string());
        }
        Ok(t)
    }

    fn term_inner(&mut self, e: &Expr, env: &Env) -> Result<Term, String> {
        let boolean = |smt: String| Term { smt, ty: Ty::Bool };
        Ok(match e {
            Expr::Var(name) => env
                .get(name)
                .cloned()
                .ok_or_else(|| format!("'{name}' is not bound by a quantifier"))?,
            Expr::Number(n) if n.contains('.') => Term {
                smt: n.clone(),
                ty: Ty::Real,
            },
            Expr::Number(n) => Term {
                smt: match n.trim_start_matches('0') {
                    "" => "0".to_string(),
                    digits => digits.to_string(),
                },
                ty: Ty::Nat,
            },
            Expr::Bool(b) => boolean(b.to_string()),
            Expr::EmptySet => Term {
                smt: String::new(),
                ty: Ty::AnySet,
            },
            Expr::Type(_) => return Err("a type is used as a value".to_string()),
            Expr::Not(a) => boolean(format!("(not {})", self.formula(a, env)?)),
            Expr::Neg(a) => {
                let a = self.term(a, env)?;
                match a.ty {
                    Ty::Nat | Ty::Int => Term {
                        smt: format!("(- {})", a.smt),
                        ty: Ty::Int,
                    },
                    Ty::Real => Term {
                        smt: format!("(- {})", a.smt),
                        ty: Ty::Real,
                    },
                    _ => return Err("'-' applied to a non-number".to_string()),
                }
            }
            Expr::Binary(op, l, r) => self.binary(*op, l, r, env)?,
            Expr::Apply(name, args) => self.apply(name, args, env)?,
            Expr::Quantified {
                universal,
                binders,
                body,
            } => {
                let mut env = env.clone();
                let mut vars = String::new();
                let mut ranges = Vec::new();
                for (name, ty) in binders {
                    let (term, range) = self.bind(name, ty, &env)?;
                    vars.push_str(&format!("({} {})", term.smt, term.ty.sort()?));
                    ranges.extend(range);
                    env.insert(name.clone(), term);
                }
                let range = format!("(and true {})", ranges.join(" "));
                let body = self.formula(body, &env)?;
                boolean(if *universal {
                    format!("(forall ({vars}) (=> {range} {body}))")
                } else {
                    format!("(exists ({vars}) (and {range} {body}))")
                })
            }
        })
    }

    fn binary(&mut self, op: BinOp, l: &Expr, r: &Expr, env: &Env) -> Result<Term, String> {
        let boolean = |smt: String| Ok(Term { smt, ty: Ty::Bool });
        match op {
            BinOp::Iff | BinOp::Implies | BinOp::Or | BinOp::And => {
                let name = match op {
                    BinOp::Iff => "=",
                    BinOp::Implies => "=>",
                    BinOp::Or => "or",
                    _ => "and",
                };
                let (l, r) = (self.formula(l, env)?, self.formula(r, env)?);
                boolean(format!("({name} {l} {r})"))
            }
            BinOp::In | BinOp::NotIn => {
                let m = self.membership(l, r, env)?;
                boolean(if op == BinOp::NotIn {
                    format!("(not {m})")
                } else {
                    m
                })
            }
            BinOp::Eq | BinOp::Ne => {
                let (l, r) = (self.term(l, env)?, self.term(r, env)?);
                let (l, r, _) = unify(l, r)?;
                boolean(if op == BinOp::Eq {
                    format!("(= {l} {r})")
                } else {
                    format!("(not (= {l} {r}))")
                })
            }
            BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => {
                let (l, r, _) = self.numbers(l, r, env)?;
                let name = match op {
                    BinOp::Lt => "<",
                    BinOp::Le => "<=",
                    BinOp::Gt => ">",
                    _ => ">=",
                };
                boolean(format!("({name} {l} {r})"))
            }
            BinOp::Add | BinOp::Sub | BinOp::Mul => {
                let (l, r, ty) = self.numbers(l, r, env)?;
                let (name, ty) = match op {
                    BinOp::Add => ("+", ty),
                    BinOp::Mul => ("*", ty),
                    // Subtraction leaves ℕ: `b-s` is the integer difference.
                    _ if ty == Ty::Nat => ("-", Ty::Int),
                    _ => ("-", ty),
                };
                Ok(Term {
                    smt: format!("({name} {l} {r})"),
                    ty,
                })
            }
            BinOp::Mod => {
                // Conventions differ for negative operands and for zero, so only
                // the case where they all agree is given a meaning.
                let l = self.term(l, env)?;
                match r {
                    Expr::Number(n)
                        if l.ty == Ty::Nat && !n.contains('.') && n.chars().any(|c| c != '0') =>
                    {
                        let n = n.trim_start_matches('0');
                        Ok(Term {
                            smt: format!("(mod {} {n})", l.smt),
                            ty: Ty::Nat,
                        })
                    }
                    _ => Err(
                        "'%' is supported only for a natural number and a positive literal"
                            .to_string(),
                    ),
                }
            }
            BinOp::Union | BinOp::Intersection | BinOp::Subset => {
                let (l, r) = (self.term(l, env)?, self.term(r, env)?);
                let (l, r, ty) = unify(l, r)?;
                if !matches!(ty, Ty::Set(_)) {
                    return Err("a set operator is applied to a non-set".to_string());
                }
                match op {
                    BinOp::Union => Ok(Term {
                        smt: format!("((_ map or) {l} {r})"),
                        ty,
                    }),
                    BinOp::Intersection => Ok(Term {
                        smt: format!("((_ map and) {l} {r})"),
                        ty,
                    }),
                    _ => boolean(format!("(= ((_ map and) {l} {r}) {l})")),
                }
            }
        }
    }

    fn numbers(&mut self, l: &Expr, r: &Expr, env: &Env) -> Result<(String, String, Ty), String> {
        let (l, r) = (self.term(l, env)?, self.term(r, env)?);
        if !l.ty.is_number() || !r.ty.is_number() {
            return Err("arithmetic or ordering on a non-number".to_string());
        }
        unify(l, r)
    }

    fn membership(&mut self, l: &Expr, r: &Expr, env: &Env) -> Result<String, String> {
        let l = self.term(l, env)?;
        // `x∈T` with a type on the right, unless a variable shadows the name.
        let type_ref = match r {
            Expr::Type(t) => Some(t.clone()),
            Expr::Var(name) if !env.contains_key(name) => Some(TypeRef::Named(name.clone())),
            _ => None,
        };
        if let Some(t) = type_ref {
            let target = self.resolve_in(&t, |n| env.contains_key(n))?;
            return match (l.ty, target) {
                (a, b) if a == b => Ok("true".to_string()),
                (Ty::Nat | Ty::Int, Ty::Int | Ty::Real) => Ok("true".to_string()),
                (Ty::Int, Ty::Nat) => Ok(format!("(>= {} 0)", l.smt)),
                _ => Err("unsupported membership test".to_string()),
            };
        }
        let r = self.term(r, env)?;
        match (l.ty, r.ty) {
            (_, Ty::AnySet) => Ok("false".to_string()),
            (Ty::Nat | Ty::Int, Ty::Set(Base::Nat | Base::Int))
            | (Ty::Real, Ty::Set(Base::Real))
            | (Ty::Bool, Ty::Set(Base::Bool)) => Ok(format!("(select {} {})", r.smt, l.smt)),
            _ => Err("unsupported membership test".to_string()),
        }
    }

    /// Unfold a `⟦Λ⟧` definition at a call.
    fn apply(&mut self, name: &str, args: &[Expr], env: &Env) -> Result<Term, String> {
        if env.contains_key(name) {
            return Err(format!("variable '{name}' is applied like a function"));
        }
        let defs = self.defs;
        let lambda = defs
            .functions
            .get(name)
            .ok_or_else(|| format!("'{name}' has no ⟦Λ⟧ definition"))?
            .as_ref()
            .map_err(|e| format!("definition of '{name}' is outside the fragment: {e}"))?;
        if self.unfolding.iter().any(|n| n == name) {
            return Err(format!("'{name}' is recursive"));
        }
        if lambda.params.len() != args.len() {
            return Err(format!(
                "'{name}' takes {} argument(s), given {}",
                lambda.params.len(),
                args.len()
            ));
        }
        let mut inner = Env::new();
        for ((param, declared), arg) in lambda.params.iter().zip(args) {
            let arg = self.term(arg, env)?;
            if let Some(declared) = declared {
                let is_parameter = |n: &str| lambda.params.iter().any(|p| p.0 == n);
                let declared = self.resolve_in(declared, is_parameter)?;
                let fits = arg.ty == declared
                    || matches!(
                        (arg.ty, declared),
                        (Ty::Nat, Ty::Int) | (Ty::AnySet, Ty::Set(_))
                    );
                if !fits {
                    return Err(format!(
                        "argument '{param}' of '{name}' is not known to have its declared type"
                    ));
                }
            }
            inner.insert(param.clone(), arg);
        }
        self.unfolding.push(name.to_string());
        let result = self.term(&lambda.body, &inner);
        self.unfolding.pop();
        result
    }
}

/// Bring two terms to a common sort.
fn unify(l: Term, r: Term) -> Result<(String, String, Ty), String> {
    let real = |t: &Term| {
        if t.ty == Ty::Real {
            t.smt.clone()
        } else {
            format!("(to_real {})", t.smt)
        }
    };
    let empty = |b: Base| format!("((as const (Array {} Bool)) false)", b.sort());
    match (l.ty, r.ty) {
        (Ty::AnySet, Ty::AnySet) => Err("element type of ∅ is unknown".to_string()),
        (Ty::AnySet, Ty::Set(b)) => Ok((empty(b), r.smt, r.ty)),
        (Ty::Set(b), Ty::AnySet) => Ok((l.smt, empty(b), l.ty)),
        (a, b) if a == b => Ok((l.smt, r.smt, a)),
        (Ty::Nat, Ty::Int) | (Ty::Int, Ty::Nat) => Ok((l.smt, r.smt, Ty::Int)),
        (a, b) if a.is_number() && b.is_number() => Ok((real(&l), real(&r), Ty::Real)),
        (Ty::Set(Base::Nat | Base::Int), Ty::Set(Base::Nat | Base::Int)) => {
            Ok((l.smt, r.smt, Ty::Set(Base::Int)))
        }
        _ => Err("operands have different types".to_string()),
    }
}
