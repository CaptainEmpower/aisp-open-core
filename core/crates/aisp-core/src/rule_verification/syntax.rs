//! Lexer and parser for the `⟦Γ⟧` rule fragment that can be sent to a solver.
//!
//! The parser must consume the *whole* rule: anything it does not recognise is
//! an error, never a silently shortened formula, because proving a prefix of a
//! rule says nothing about the rule.

/// Upper bound on tokens in one rule or definition.
const MAX_TOKENS: usize = 2_000;
/// Upper bound on expression nesting (also bounds recursion in later passes).
const MAX_DEPTH: usize = 128;
/// Upper bound on the length of a number. Z3's time limit does not cover the
/// arithmetic on one, which takes many times the limit for 100,000 digits.
const MAX_DIGITS: usize = 1_000;

/// Binary operators of the fragment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum BinOp {
    Iff,
    Implies,
    Or,
    And,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    In,
    NotIn,
    Subset,
    Add,
    Sub,
    Mul,
    Mod,
    Union,
    Intersection,
}

/// A type as written in a rule or a `⟦Σ⟧` definition.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum TypeRef {
    Named(String),
    PowerSet(Box<TypeRef>),
}

/// Expression of the fragment.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Expr {
    Var(String),
    Number(String),
    Bool(bool),
    EmptySet,
    /// A type used as a set, e.g. the right-hand side of `x∈ℕ`.
    Type(TypeRef),
    Not(Box<Expr>),
    Neg(Box<Expr>),
    Binary(BinOp, Box<Expr>, Box<Expr>),
    Apply(String, Vec<Expr>),
    Quantified {
        universal: bool,
        binders: Vec<(String, TypeRef)>,
        body: Box<Expr>,
    },
}

/// A `name≜λ(params).body` definition.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Lambda {
    pub params: Vec<(String, Option<TypeRef>)>,
    pub body: Expr,
}

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    Ident(String),
    Num(String),
    Sym(char),
    /// `(` directly after an identifier: an application, not a grouping.
    Call,
}

/// Symbols that a rule gives a meaning of its own, whatever the document defines.
/// Those of types are not among them: a definition replaces their meaning.
pub(super) fn is_built_in(name: &str) -> bool {
    matches!(name, "true" | "false")
        || name.chars().count() == 1
            && name.contains(|c| "⊤⊥∅𝒫λ∀∃¬￢∧∨⇒→⇔↔=≡≠<≤>≥∈∉⊆+-*×·%∪∩".contains(c))
}

/// Comments must be gone already: here their signs are unsupported symbols, so a
/// disagreement on what is a comment cannot shorten a formula.
fn lex(src: &str) -> Result<Vec<Tok>, String> {
    let chars: Vec<char> = src.chars().collect();
    let mut toks = Vec::new();
    let mut i = 0;
    let mut after_ident = false;
    while i < chars.len() {
        let c = chars[i];
        if c.is_whitespace() {
            i += 1;
            after_ident = false;
            continue;
        }
        let was_ident = std::mem::replace(&mut after_ident, false);
        if c.is_ascii_alphabetic() || c == '_' {
            let start = i;
            while i < chars.len() && (chars[i].is_ascii_alphanumeric() || chars[i] == '_') {
                i += 1;
            }
            toks.push(Tok::Ident(chars[start..i].iter().collect()));
            after_ident = true;
        } else if c.is_ascii_digit() {
            let start = i;
            while i < chars.len() && chars[i].is_ascii_digit() {
                i += 1;
            }
            if chars.get(i) == Some(&'.') && chars.get(i + 1).is_some_and(|d| d.is_ascii_digit()) {
                i += 1;
                while i < chars.len() && chars[i].is_ascii_digit() {
                    i += 1;
                }
            }
            if chars
                .get(i)
                .is_some_and(|d| d.is_ascii_alphabetic() || *d == '_')
            {
                return Err("identifier starting with a digit".to_string());
            }
            if i - start > MAX_DIGITS {
                return Err(format!("number longer than {MAX_DIGITS} digits"));
            }
            toks.push(Tok::Num(chars[start..i].iter().collect()));
        } else {
            toks.push(if c == '(' && was_ident {
                Tok::Call
            } else {
                Tok::Sym(c)
            });
            i += 1;
        }
        if toks.len() > MAX_TOKENS {
            return Err(format!("longer than {MAX_TOKENS} tokens"));
        }
    }
    Ok(toks)
}

/// Parse a complete rule.
pub(super) fn parse_rule(src: &str) -> Result<Expr, String> {
    let mut p = Parser::new(src)?;
    let e = p.expr()?;
    p.finish()?;
    Ok(e)
}

/// The names a statement defines, each with what it means or why that is not
/// known. A name is returned whatever its definition looks like, because a
/// definition that is ignored leaves another, or a built-in meaning, standing.
type Defined<T> = Vec<(String, Result<T, String>)>;

/// Parse `Name≜Type`.
pub(super) fn parse_type_definition(src: &str) -> Defined<TypeRef> {
    parse_definition(src, Parser::type_ref)
}

/// Parse `name≜λ(params).body`.
pub(super) fn parse_function_definition(src: &str) -> Defined<Lambda> {
    parse_definition(src, Parser::lambda)
}

fn parse_definition<T>(src: &str, value: fn(&mut Parser) -> Result<T, String>) -> Defined<T> {
    let names = defined_names(src);
    let Some((head, rest)) = src.split_once(['≜', '≔']) else {
        return Vec::new();
    };
    if names.len() == 1 && names[0] == head.trim() {
        let parsed = Parser::new(rest).and_then(|mut p| {
            let v = value(&mut p)?;
            p.finish()?;
            Ok(v)
        });
        return names.into_iter().zip([parsed]).collect();
    }
    let reason = || "not defined as 'name≜…'".to_string();
    names.into_iter().map(|n| (n, Err(reason()))).collect()
}

/// Every name to the left of `≜` or `≔`: `f` in `f(x)≜…`, `a` and `b` in
/// `(a,b)≜…`, and `T` in `T:Type≜…`.
pub(crate) fn defined_names(src: &str) -> Vec<String> {
    let Some((head, _)) = src.split_once(['≜', '≔']) else {
        return Vec::new();
    };
    let mut names: Vec<String> = Vec::new();
    let mut word = String::new();
    let mut depth = 0;
    let mut annotation = None; // the depth of the `:` before it
    let mut parameters = false; // a bracket here would hold them
    for c in head.chars().chain([',']) {
        if !c.is_whitespace() && !"()[]{}⟨⟩,:|".contains(c) {
            word.push(c);
            continue;
        }
        if !word.is_empty() {
            let word = std::mem::take(&mut word);
            if annotation.is_none() && (depth == 0 || !parameters) {
                parameters |= depth == 0;
                names.push(word);
            }
        }
        match c {
            '(' | '[' | '{' | '⟨' => depth += 1,
            ')' | ']' | '}' | '⟩' => {
                depth -= 1;
                annotation = annotation.filter(|at| *at <= depth);
            }
            ':' if annotation.is_none() => annotation = Some(depth),
            ',' => {
                annotation = annotation.filter(|at| *at < depth);
                parameters &= depth > 0;
            }
            _ => {}
        }
    }
    names
}

/// `true` and `false` are constants wherever they are read, so nothing may bind them.
fn check_bindable(name: &str) -> Result<(), String> {
    if matches!(name, "true" | "false") {
        return Err(format!("cannot bind '{name}' here"));
    }
    Ok(())
}

struct Parser {
    toks: Vec<Tok>,
    pos: usize,
    depth: usize,
}

impl Parser {
    fn new(src: &str) -> Result<Self, String> {
        Ok(Self {
            toks: lex(src)?,
            pos: 0,
            depth: 0,
        })
    }

    fn peek(&self) -> Option<&Tok> {
        self.toks.get(self.pos)
    }

    fn eat(&mut self, c: char) -> bool {
        let hit = self.peek() == Some(&Tok::Sym(c));
        if hit {
            self.pos += 1;
        }
        hit
    }

    fn eat_any(&mut self, cs: &[char]) -> bool {
        cs.iter().any(|&c| self.eat(c))
    }

    fn expect(&mut self, c: char) -> Result<(), String> {
        if self.eat(c) {
            Ok(())
        } else {
            Err(format!("expected '{c}', found {}", self.found()))
        }
    }

    fn found(&self) -> String {
        match self.peek() {
            None => "end of rule".to_string(),
            Some(Tok::Ident(s)) | Some(Tok::Num(s)) => format!("'{s}'"),
            Some(Tok::Sym(c)) => format!("'{c}'"),
            Some(Tok::Call) => "'('".to_string(),
        }
    }

    fn ident(&mut self) -> Result<String, String> {
        match self.peek() {
            Some(Tok::Ident(s)) => {
                let s = s.clone();
                self.pos += 1;
                Ok(s)
            }
            _ => Err(format!("expected a name, found {}", self.found())),
        }
    }

    fn finish(&mut self) -> Result<(), String> {
        while self.eat(';') {}
        match self.peek() {
            None => Ok(()),
            Some(_) => Err(format!("unsupported syntax at {}", self.found())),
        }
    }

    fn nested<T>(&mut self, f: impl FnOnce(&mut Self) -> Result<T, String>) -> Result<T, String> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return Err(format!("nested deeper than {MAX_DEPTH} levels"));
        }
        let r = f(self);
        self.depth -= 1;
        r
    }

    /// Loosest level: `⇒`, right-associative, and `⇔`. The specification gives
    /// them one precedence, unlike common practice, so mixtures are rejected.
    fn expr(&mut self) -> Result<Expr, String> {
        self.nested(|p| {
            let left = p.disjunction()?;
            if p.eat_any(&['⇔', '↔']) {
                let right = p.disjunction()?;
                if matches!(p.peek(), Some(Tok::Sym('⇔' | '↔' | '⇒' | '→'))) {
                    return Err("⇔ next to ⇔ or ⇒ is ambiguous; add parentheses".to_string());
                }
                return Ok(bin(BinOp::Iff, left, right));
            }
            if p.eat_any(&['⇒', '→']) {
                return p.implication(left);
            }
            Ok(left)
        })
    }

    /// The rest of `left⇒…`.
    fn implication(&mut self, left: Expr) -> Result<Expr, String> {
        self.nested(|p| {
            let mut right = p.disjunction()?;
            if p.eat_any(&['⇒', '→']) {
                right = p.implication(right)?;
            }
            if matches!(p.peek(), Some(Tok::Sym('⇔' | '↔'))) {
                return Err("⇔ next to ⇔ or ⇒ is ambiguous; add parentheses".to_string());
            }
            Ok(bin(BinOp::Implies, left, right))
        })
    }

    fn disjunction(&mut self) -> Result<Expr, String> {
        self.left_chain(Self::conjunction, |c| (c == '∨').then_some(BinOp::Or))
    }

    fn conjunction(&mut self) -> Result<Expr, String> {
        self.left_chain(Self::negation, |c| (c == '∧').then_some(BinOp::And))
    }

    /// Left-associative operators. A chain builds a tree as deep as it is long,
    /// so its length counts against the nesting bound too.
    fn left_chain(
        &mut self,
        operand: fn(&mut Self) -> Result<Expr, String>,
        op: fn(char) -> Option<BinOp>,
    ) -> Result<Expr, String> {
        let mut left = operand(self)?;
        let mut length = 0;
        while let Some(Tok::Sym(c)) = self.peek() {
            let Some(o) = op(*c) else { break };
            self.pos += 1;
            length += 1;
            if length > MAX_DEPTH {
                return Err(format!("operator chain longer than {MAX_DEPTH}"));
            }
            let right = operand(self)?;
            left = bin(o, left, right);
        }
        Ok(left)
    }

    fn negation(&mut self) -> Result<Expr, String> {
        if self.eat_any(&['¬', '￢']) {
            return self.nested(|p| Ok(Expr::Not(Box::new(p.negation()?))));
        }
        if matches!(self.peek(), Some(Tok::Sym('∀' | '∃'))) {
            return self.quantified();
        }
        self.comparison()
    }

    fn comparison(&mut self) -> Result<Expr, String> {
        let left = self.additive()?;
        let Some(op) = self.comparison_op() else {
            return Ok(left);
        };
        self.pos += 1;
        // `a≡¬b`: a negated operand on the right of a comparison.
        let right = if self.eat_any(&['¬', '￢']) {
            Expr::Not(Box::new(self.additive()?))
        } else {
            self.additive()?
        };
        if self.comparison_op().is_some() {
            return Err("chained comparison is ambiguous; join with ∧".to_string());
        }
        Ok(bin(op, left, right))
    }

    fn comparison_op(&self) -> Option<BinOp> {
        let Some(Tok::Sym(c)) = self.peek() else {
            return None;
        };
        Some(match c {
            '=' | '≡' => BinOp::Eq,
            '≠' => BinOp::Ne,
            '<' => BinOp::Lt,
            '≤' => BinOp::Le,
            '>' => BinOp::Gt,
            '≥' => BinOp::Ge,
            '∈' => BinOp::In,
            '∉' => BinOp::NotIn,
            '⊆' => BinOp::Subset,
            _ => return None,
        })
    }

    fn additive(&mut self) -> Result<Expr, String> {
        let mut left = self.multiplicative()?;
        let mut previous: Option<BinOp> = None;
        let mut length = 0;
        while let Some(Tok::Sym(c)) = self.peek() {
            let op = match c {
                '+' => BinOp::Add,
                '-' => BinOp::Sub,
                '∪' => BinOp::Union,
                '∩' => BinOp::Intersection,
                _ => break,
            };
            // `∪` and `∩` have no agreed relative precedence.
            let is_set = |o: BinOp| matches!(o, BinOp::Union | BinOp::Intersection);
            if previous.is_some_and(|p| p != op && (is_set(p) || is_set(op))) {
                return Err("mixed ∪ and ∩ is ambiguous; add parentheses".to_string());
            }
            previous = Some(op);
            self.pos += 1;
            length += 1;
            if length > MAX_DEPTH {
                return Err(format!("operator chain longer than {MAX_DEPTH}"));
            }
            let right = self.multiplicative()?;
            left = bin(op, left, right);
        }
        Ok(left)
    }

    fn multiplicative(&mut self) -> Result<Expr, String> {
        self.left_chain(Self::primary, |c| match c {
            '*' | '×' | '·' => Some(BinOp::Mul),
            '%' => Some(BinOp::Mod),
            _ => None,
        })
    }

    fn primary(&mut self) -> Result<Expr, String> {
        if self.eat('(') {
            let e = self.expr()?;
            self.expect(')')?;
            return Ok(e);
        }
        if self.eat('-') {
            return self.nested(|p| Ok(Expr::Neg(Box::new(p.primary()?))));
        }
        for (c, e) in [
            ('⊤', Expr::Bool(true)),
            ('⊥', Expr::Bool(false)),
            ('∅', Expr::EmptySet),
        ] {
            if self.eat(c) {
                return Ok(e);
            }
        }
        match self.peek().cloned() {
            Some(Tok::Num(n)) => {
                self.pos += 1;
                Ok(Expr::Number(n))
            }
            Some(Tok::Ident(name)) => {
                self.pos += 1;
                if self.peek() == Some(&Tok::Call) {
                    self.pos += 1;
                    let mut args = vec![self.expr()?];
                    while self.eat(',') {
                        args.push(self.expr()?);
                    }
                    self.expect(')')?;
                    return Ok(Expr::Apply(name, args));
                }
                Ok(match name.as_str() {
                    "true" => Expr::Bool(true),
                    "false" => Expr::Bool(false),
                    _ => Expr::Var(name),
                })
            }
            Some(Tok::Sym('ℕ' | 'ℤ' | 'ℝ' | '𝔹' | '𝒫')) => {
                Ok(Expr::Type(self.type_ref()?))
            }
            Some(Tok::Sym(c @ ('□' | '◊' | '○' | '◯'))) => {
                Err(format!("temporal operator {c} is outside the fragment"))
            }
            _ => Err(format!("unsupported syntax at {}", self.found())),
        }
    }

    /// `∀a,b∈T,c∈U:body`, `∀x:T→body` or `∀x:T.body`. The body extends as far
    /// right as possible.
    fn quantified(&mut self) -> Result<Expr, String> {
        self.nested(|p| {
            let universal = p.eat('∀');
            if !universal {
                p.expect('∃')?;
            }
            let mut binders: Vec<(String, TypeRef)> = Vec::new();
            loop {
                let mut names = vec![p.ident()?];
                while p.eat(',') {
                    names.push(p.ident()?);
                }
                let arrow_form = if p.eat('∈') {
                    false
                } else if p.eat(':') {
                    true
                } else {
                    return Err(format!(
                        "quantified variable without a domain at {}",
                        p.found()
                    ));
                };
                let ty = p.type_ref()?;
                for name in names {
                    check_bindable(&name)?;
                    if binders.iter().any(|b| b.0 == name) {
                        return Err(format!("cannot bind '{name}' here"));
                    }
                    binders.push((name, ty.clone()));
                }
                if arrow_form {
                    if !p.eat_any(&['→', '.']) {
                        return Err(
                            "quantified variable without a domain (write ∀x∈T:… or ∀x:T→…)"
                                .to_string(),
                        );
                    }
                    break;
                }
                if p.eat(',') {
                    continue;
                }
                p.expect(':')?;
                break;
            }
            let body = Box::new(p.expr()?);
            Ok(Expr::Quantified {
                universal,
                binders,
                body,
            })
        })
    }

    fn type_ref(&mut self) -> Result<TypeRef, String> {
        self.nested(|p| match p.peek().cloned() {
            Some(Tok::Ident(name)) => {
                p.pos += 1;
                Ok(TypeRef::Named(name))
            }
            Some(Tok::Sym(c @ ('ℕ' | 'ℤ' | 'ℝ' | '𝔹'))) => {
                p.pos += 1;
                Ok(TypeRef::Named(c.to_string()))
            }
            Some(Tok::Sym('𝒫')) => {
                p.pos += 1;
                p.expect('(')?;
                let inner = p.type_ref()?;
                p.expect(')')?;
                Ok(TypeRef::PowerSet(Box::new(inner)))
            }
            _ => Err(format!("unsupported type at {}", p.found())),
        })
    }

    fn lambda(&mut self) -> Result<Lambda, String> {
        self.expect('λ')?;
        let parens = self.eat('(');
        let mut params: Vec<(String, Option<TypeRef>)> = Vec::new();
        loop {
            let name = self.ident()?;
            check_bindable(&name)?;
            if params.iter().any(|p| p.0 == name) {
                return Err(format!("duplicate parameter '{name}'"));
            }
            let ty = if self.eat(':') {
                Some(self.type_ref()?)
            } else {
                None
            };
            params.push((name, ty));
            if !(parens && self.eat(',')) {
                break;
            }
        }
        if parens {
            self.expect(')')?;
        }
        self.expect('.')?;
        Ok(Lambda {
            params,
            body: self.expr()?,
        })
    }
}

fn bin(op: BinOp, l: Expr, r: Expr) -> Expr {
    Expr::Binary(op, Box::new(l), Box::new(r))
}
