//! Structured models of well-formed statements.
//!
//! [`notation`](super::notation) decides what is AISP; this module gives the
//! part of it that has one reading a structure. What has none, or more than one,
//! returns `None` and is kept as text: `a<b<c`, `a⇒b⇔c` and `a∪b∩c` are left out
//! for the same reasons as in `rule_verification`.
//!
//! Precedence follows `Prec` in the specification (`⟦Σ:Grammar⟧`):
//! `λ∀∃ < →⇒↔ < ∨ < ∧ < ¬ < ≡∈⊆ < ⊕ < × < ∘ < .`

use self::levels::Levels;
use super::notation::{tokenize, Kind, Token};
use crate::ast::canonical::{
    BasicType, BinaryOperator, ConstantValue, LambdaExpression, LogicalExpression, LogicalRule,
    Parameter, Quantifier, QuantifierKind, TemporalOperator, TypeExpression, UnaryOperator,
};
use std::collections::HashSet;

mod levels;

/// Bound on nesting, each level of which is some stack frames here. They must fit
/// the 2 MiB of a spawned thread in an unoptimized build too.
const MAX_DEPTH: usize = 64;

/// Bound on the depth of a model, which grows with both nesting and the length of
/// operator chains. `serde_json` reads 128 levels, some of which are the document's
/// and some may be those of a value that holds it.
const MAX_LEVELS: usize = 100;

/// From 2⁵³ on, `f64` cannot tell every integer from its neighbours.
const NUMBER_LIMIT: f64 = 9_007_199_254_740_992.0;

/// Model `Name≜type`.
pub(super) fn type_definition(statement: &str) -> Option<(String, TypeExpression)> {
    whole(statement, |m| {
        let name = m.defined_name()?;
        let value = match m.number() {
            Some(n) => TypeExpression::Constant(n),
            None => m.type_expression()?,
        };
        Some((name, value))
    })
}

/// Model `name≜λ(params).body`, or `name≜other` for a name, constant or power.
pub(super) fn function_definition(statement: &str) -> Option<(String, LambdaExpression)> {
    whole(statement, |m| {
        let name = m.defined_name()?;
        if m.kind() == Some(Kind::Lambda) {
            return Some((name, m.lambda()?));
        }
        if !matches!(m.kind(), Some(Kind::Name | Kind::Literal)) {
            return None;
        }
        let body = m.primary()?;
        let is_text = matches!(
            body,
            LogicalExpression::Constant(ConstantValue::String(_)) | LogicalExpression::Case(_)
        );
        if is_text {
            return None;
        }
        let lambda = LambdaExpression {
            parameters: Vec::new(),
            body,
            span: None,
        };
        Some((name, lambda))
    })
}

/// Model a rule, or `name≜formula`.
pub(super) fn rule(statement: &str) -> Option<LogicalRule> {
    let expression = whole(statement, |m| {
        let Some(name) = m.defined_name() else {
            m.next = 0;
            return m.expression();
        };
        Some(binary(
            BinaryOperator::Definition,
            LogicalExpression::Variable(name),
            m.expression()?,
        ))
    })?;
    let (quantifier, expression) = match expression {
        LogicalExpression::Quantified { quantifier, body } => (Some(quantifier), *body),
        other => (None, other),
    };
    Some(LogicalRule {
        quantifier,
        expression,
        raw_text: statement.to_string(),
        span: None,
    })
}

/// Model an expression that is not a statement of its own.
pub(super) fn expression(text: &str) -> Option<LogicalExpression> {
    whole(text, |m| m.expression())
}

/// The result of `read`, if it reads all of `text` and is not too deep.
fn whole<T: Levels>(text: &str, read: impl FnOnce(&mut Model) -> Option<T>) -> Option<T> {
    let mut model = Model {
        text,
        tokens: tokenize(text, 0),
        next: 0,
        depth: 0,
    };
    let value = read(&mut model)?;
    while model.kind() == Some(Kind::Semicolon) {
        model.next += 1;
    }
    if model.kind().is_some() {
        return None;
    }
    not_too_deep(value)
}

fn binary(op: BinaryOperator, l: LogicalExpression, r: LogicalExpression) -> LogicalExpression {
    LogicalExpression::Binary {
        op,
        left: Box::new(l),
        right: Box::new(r),
    }
}

fn unary(op: UnaryOperator, operand: LogicalExpression) -> LogicalExpression {
    LogicalExpression::Unary {
        op,
        operand: Box::new(operand),
    }
}

/// `x²` as `x` and `2`, `ℝⁿ` as `ℝ` and `n`. Other marks belong to the name, as in
/// `ℝ⁺`, but `x⁻¹` and `xⁿ²` have an exponent that is not modelled.
fn split_exponent(name: &str) -> Option<(&str, Option<LogicalExpression>)> {
    const DIGITS: [char; 10] = ['⁰', '¹', '²', '³', '⁴', '⁵', '⁶', '⁷', '⁸', '⁹'];
    let digit = |c: char| DIGITS.iter().position(|d| *d == c);
    let is_part = |c: char| digit(c).is_some() || matches!(c, '⁺' | '⁻' | 'ⁿ');
    if let Some(base) = name.strip_suffix('ⁿ') {
        let exponent = LogicalExpression::Variable("n".to_string());
        return (!base.ends_with(is_part)).then_some((base, Some(exponent)));
    }
    let base = name.trim_end_matches(|c| digit(c).is_some());
    if base.len() == name.len() {
        return Some((name, None));
    }
    if base.ends_with(is_part) {
        return None;
    }
    let value = name[base.len()..]
        .chars()
        .filter_map(digit)
        .fold(0.0, |n, d| n * 10.0 + d as f64);
    if value >= NUMBER_LIMIT {
        return None;
    }
    let exponent = LogicalExpression::Constant(ConstantValue::Number(value));
    Some((base, Some(exponent)))
}

fn not_too_deep<T: Levels>(value: T) -> Option<T> {
    (value.levels() <= MAX_LEVELS).then_some(value)
}

fn to_power(base: LogicalExpression, exponent: Option<LogicalExpression>) -> LogicalExpression {
    match exponent {
        Some(e) => binary(BinaryOperator::Power, base, e),
        None => base,
    }
}

fn parse_number(text: &str) -> Option<f64> {
    text.parse().ok().filter(|n: &f64| n.abs() < NUMBER_LIMIT)
}

struct Model<'a> {
    text: &'a str,
    tokens: Vec<Token>,
    next: usize,
    depth: usize,
}

impl<'a> Model<'a> {
    fn kind_at(&self, i: usize) -> Option<Kind> {
        self.tokens.get(i).map(|t| t.kind)
    }

    fn kind(&self) -> Option<Kind> {
        self.kind_at(self.next)
    }

    fn text_at(&self, i: usize) -> &'a str {
        self.tokens
            .get(i)
            .map_or("", |t| &self.text[t.span.clone()])
    }

    fn eat(&mut self, symbols: &[&str]) -> bool {
        let hit = symbols.contains(&self.text_at(self.next));
        self.next += usize::from(hit);
        hit
    }

    fn expect(&mut self, symbol: &str) -> Option<()> {
        self.eat(&[symbol]).then_some(())
    }

    /// Whether the next token directly follows the one before it.
    fn touches(&self) -> bool {
        self.next > 0
            && self
                .tokens
                .get(self.next)
                .is_some_and(|t| t.span.start == self.tokens[self.next - 1].span.end)
    }

    fn name(&mut self) -> Option<String> {
        if self.kind() != Some(Kind::Name) {
            return None;
        }
        self.next += 1;
        Some(self.text_at(self.next - 1).to_string())
    }

    fn number(&mut self) -> Option<f64> {
        if self.kind() != Some(Kind::Literal) {
            return None;
        }
        let number = parse_number(self.text_at(self.next))?;
        self.next += 1;
        Some(number)
    }

    /// `name≜` or `name≔`
    fn defined_name(&mut self) -> Option<String> {
        let name = self.name()?;
        self.eat(&["≜", "≔"]).then_some(name)
    }

    fn nested<T>(&mut self, read: impl FnOnce(&mut Self) -> Option<T>) -> Option<T> {
        self.depth += 1;
        let value = if self.depth <= MAX_DEPTH {
            read(self)
        } else {
            None
        };
        self.depth -= 1;
        value
    }

    /// `item,item…` and then `close`. Reads at least one item.
    fn list<T>(
        &mut self,
        close: &str,
        mut item: impl FnMut(&mut Self) -> Option<T>,
    ) -> Option<Vec<T>> {
        let mut items = vec![item(self)?];
        while self.eat(&[","]) {
            items.push(item(self)?);
        }
        self.expect(close)?;
        Some(items)
    }

    // Expressions, from the loosest level

    fn expression(&mut self) -> Option<LogicalExpression> {
        self.nested(|m| {
            let left = m.disjunction()?;
            let is_iff = m.eat(&["⇔", "↔", "<=>"]);
            if is_iff {
                let right = m.disjunction()?;
                let mixed = ["⇔", "↔", "<=>", "⇒", "→", "=>", "->"];
                return (!m.eat(&mixed))
                    .then(|| binary(BinaryOperator::Biconditional, left, right));
            }
            m.implication(left)
        })
        // Here too, so that nothing much deeper is ever built.
        .and_then(not_too_deep)
    }

    /// `left`, and the rest of `left⇒…` if there is one.
    fn implication(&mut self, left: LogicalExpression) -> Option<LogicalExpression> {
        if !self.eat(&["⇒", "→", "=>", "->"]) {
            return Some(left);
        }
        self.nested(|m| {
            let right = m.disjunction()?;
            let right = m.implication(right)?;
            let mixed = m.eat(&["⇔", "↔", "<=>"]);
            (!mixed).then(|| binary(BinaryOperator::Implication, left, right))
        })
    }

    /// Left-associative operators of one level. Those in different groups have
    /// no agreed order.
    fn chain(
        &mut self,
        operand: fn(&mut Self) -> Option<LogicalExpression>,
        operator: fn(&str) -> Option<(BinaryOperator, u8)>,
    ) -> Option<LogicalExpression> {
        let mut left = operand(self)?;
        let mut group = None;
        let mut depth = 0;
        while let Some((op, in_group)) = operator(self.text_at(self.next)) {
            self.next += 1;
            if *group.get_or_insert(in_group) != in_group {
                return None;
            }
            if depth == 0 {
                depth = left.levels();
            }
            let right = operand(self)?;
            depth = 2 + depth.max(right.levels());
            if depth > MAX_LEVELS {
                return None;
            }
            left = binary(op, left, right);
        }
        Some(left)
    }

    fn disjunction(&mut self) -> Option<LogicalExpression> {
        self.chain(Self::conjunction, |s| {
            matches!(s, "∨" | "||").then_some((BinaryOperator::Or, 0))
        })
    }

    fn conjunction(&mut self) -> Option<LogicalExpression> {
        self.chain(Self::prefixed, |s| {
            matches!(s, "∧" | "&&").then_some((BinaryOperator::And, 0))
        })
    }

    /// `¬`, `□` and `◊` apply to a whole comparison, a quantifier to all that follows.
    fn prefixed(&mut self) -> Option<LogicalExpression> {
        let temporal = match self.text_at(self.next) {
            "∀" | "∃" | "∃!" => return self.nested(Self::quantified),
            "¬" | "￢" => None,
            "□" => Some(TemporalOperator::Always),
            "◊" | "◇" => Some(TemporalOperator::Eventually),
            "○" | "◯" => Some(TemporalOperator::Next),
            _ => return self.comparison(),
        };
        self.next += 1;
        let operand = self.nested(Self::prefixed)?;
        Some(match temporal {
            Some(op) => LogicalExpression::Temporal {
                op,
                operand: Box::new(operand),
            },
            None => unary(UnaryOperator::Not, operand),
        })
    }

    fn comparison(&mut self) -> Option<LogicalExpression> {
        let left = self.additive()?;
        let Some(compare) = comparison(self.text_at(self.next)) else {
            return Some(left);
        };
        self.next += 1;
        // `a≡¬b`
        let right = if self.eat(&["¬", "￢"]) {
            unary(UnaryOperator::Not, self.additive()?)
        } else {
            self.additive()?
        };
        // `a<b<c`
        if comparison(self.text_at(self.next)).is_some() {
            return None;
        }
        let member = |element, set| LogicalExpression::Membership {
            element: Box::new(element),
            set: Box::new(set),
        };
        Some(match compare {
            Comparison::Operator(op) => binary(op, left, right),
            Comparison::Member => member(left, right),
            Comparison::NotMember => unary(UnaryOperator::Not, member(left, right)),
            Comparison::Superset => binary(BinaryOperator::Subset, right, left),
        })
    }

    fn additive(&mut self) -> Option<LogicalExpression> {
        self.chain(Self::multiplicative, |s| {
            Some(match s {
                "+" => (BinaryOperator::Add, 0),
                "-" | "−" => (BinaryOperator::Subtract, 0),
                "∪" => (BinaryOperator::Union, 1),
                "∩" => (BinaryOperator::Intersection, 2),
                "⊕" => (BinaryOperator::DirectSum, 3),
                _ => return None,
            })
        })
    }

    fn multiplicative(&mut self) -> Option<LogicalExpression> {
        self.chain(Self::composition, |s| {
            Some(match s {
                "*" | "×" | "·" => (BinaryOperator::Multiply, 0),
                "/" | "÷" => (BinaryOperator::Divide, 0),
                "%" => (BinaryOperator::Modulo, 0),
                _ => return None,
            })
        })
    }

    fn composition(&mut self) -> Option<LogicalExpression> {
        self.chain(Self::negative, |s| {
            (s == "∘").then_some((BinaryOperator::Compose, 0))
        })
    }

    fn negative(&mut self) -> Option<LogicalExpression> {
        if self.eat(&["-", "−"]) {
            let operand = self.nested(Self::negative)?;
            return Some(unary(UnaryOperator::Negate, operand));
        }
        let base = self.postfixed()?;
        if self.eat(&["^"]) {
            // Right-associative: `a^b^c` is `a^(b^c)`.
            let exponent = self.nested(Self::negative)?;
            return Some(binary(BinaryOperator::Power, base, exponent));
        }
        Some(base)
    }

    /// Calls, indexes, fields and exponents, which touch what they apply to.
    fn postfixed(&mut self) -> Option<LogicalExpression> {
        let mut value = self.primary()?;
        let mut depth = 0;
        while self.touches() {
            // Each adds at least two levels to what it applies to.
            depth = 2 + if depth == 0 { value.levels() } else { depth };
            if depth > MAX_LEVELS {
                return None;
            }
            match self.kind() {
                Some(Kind::Postfix) => {
                    let ("", Some(exponent)) = split_exponent(self.text_at(self.next))? else {
                        return None;
                    };
                    self.next += 1;
                    value = binary(BinaryOperator::Power, value, exponent);
                }
                Some(Kind::Open('(')) => {
                    self.next += 1;
                    let mut arguments = if self.eat(&[")"]) {
                        Vec::new()
                    } else {
                        self.list(")", Self::expression)?
                    };
                    let is_power_set =
                        matches!(&value, LogicalExpression::Variable(name) if name == "𝒫");
                    value = if is_power_set && arguments.len() == 1 {
                        unary(UnaryOperator::PowerSet, arguments.remove(0))
                    } else {
                        LogicalExpression::Application {
                            function: Box::new(value),
                            arguments,
                        }
                    };
                }
                Some(Kind::Open('[')) => {
                    self.next += 1;
                    value = LogicalExpression::Index {
                        collection: Box::new(value),
                        indexes: self.list("]", Self::expression)?,
                    };
                }
                // `f{…}` and `f⟨…⟩` have several uses.
                Some(Kind::Open(_)) => return None,
                Some(Kind::Infix) if self.text_at(self.next) == "." => {
                    self.next += 1;
                    if !self.touches() {
                        return None;
                    }
                    let name = self.name()?;
                    let (field, exponent) = split_exponent(&name)?;
                    if field.is_empty() {
                        return None;
                    }
                    let field = LogicalExpression::Field {
                        record: Box::new(value),
                        field: field.to_string(),
                    };
                    value = to_power(field, exponent);
                }
                _ => break,
            }
        }
        Some(value)
    }

    fn primary(&mut self) -> Option<LogicalExpression> {
        let text = self.text_at(self.next);
        let kind = self.kind()?;
        if kind == Kind::Lambda {
            return self.nested(|m| Some(LogicalExpression::Lambda(Box::new(m.lambda()?))));
        }
        self.next += 1;
        match kind {
            Kind::Literal => {
                let quoted = text
                    .strip_prefix(['"', '\''])
                    .and_then(|t| t.strip_suffix(['"', '\'']));
                let value = match quoted {
                    Some(content) => ConstantValue::String(content.to_string()),
                    None => {
                        let (number, exponent) = split_exponent(text)?;
                        let number = ConstantValue::Number(parse_number(number)?);
                        return Some(to_power(LogicalExpression::Constant(number), exponent));
                    }
                };
                Some(LogicalExpression::Constant(value))
            }
            Kind::Name => match text {
                "⊤" | "true" => Some(LogicalExpression::Constant(ConstantValue::Boolean(true))),
                "⊥" | "false" => Some(LogicalExpression::Constant(ConstantValue::Boolean(false))),
                "∅" => Some(LogicalExpression::Set(Vec::new())),
                "case" if self.touches() && self.eat(&["["]) => {
                    let branches = self.nested(|m| m.list("]", Self::branch))?;
                    Some(LogicalExpression::Case(branches))
                }
                _ => {
                    let (base, exponent) = split_exponent(text)?;
                    if base.is_empty() {
                        return None;
                    }
                    let variable = LogicalExpression::Variable(base.to_string());
                    Some(to_power(variable, exponent))
                }
            },
            Kind::Open('(') => {
                let mut items = self.list(")", Self::expression)?;
                Some(if items.len() == 1 {
                    items.remove(0)
                } else {
                    LogicalExpression::Tuple(items)
                })
            }
            Kind::Open('⟨') => Some(LogicalExpression::Tuple(self.list("⟩", Self::expression)?)),
            Kind::Open('[') if self.eat(&["]"]) => Some(LogicalExpression::List(Vec::new())),
            Kind::Open('[') => Some(LogicalExpression::List(self.list("]", Self::expression)?)),
            Kind::Open('{') if self.eat(&["}"]) => Some(LogicalExpression::Set(Vec::new())),
            Kind::Open('{') => {
                let first = self.expression()?;
                if self.eat(&["|"]) {
                    let condition = Box::new(self.expression()?);
                    self.expect("}")?;
                    return Some(LogicalExpression::Comprehension {
                        element: Box::new(first),
                        condition,
                    });
                }
                let mut items = vec![first];
                if self.eat(&[","]) {
                    items.extend(self.list("}", Self::expression)?);
                } else {
                    self.expect("}")?;
                }
                Some(LogicalExpression::Set(items))
            }
            Kind::Bar(bar) => {
                let operand = self.expression()?;
                self.expect(text)?;
                let op = if bar == '|' {
                    UnaryOperator::Size
                } else {
                    UnaryOperator::Norm
                };
                Some(unary(op, operand))
            }
            Kind::If => {
                let condition = Box::new(self.expression()?);
                self.expect("then")?;
                let then = Box::new(self.expression()?);
                self.expect("else")?;
                Some(LogicalExpression::Conditional {
                    condition,
                    then,
                    otherwise: Box::new(self.expression()?),
                })
            }
            _ => None,
        }
    }

    /// `condition→value`, in `case[…]`
    fn branch(&mut self) -> Option<(LogicalExpression, LogicalExpression)> {
        let condition = self.disjunction()?;
        self.eat(&["→", "↦"]).then_some(())?;
        Some((condition, self.expression()?))
    }

    /// `λx.body`, `λx y.body`, `λ(x:T,y).body` or `λ.body`
    fn lambda(&mut self) -> Option<LambdaExpression> {
        self.next += 1;
        let mut parameters: Vec<Parameter> = Vec::new();
        let mut names = HashSet::new();
        let brackets = self.eat(&["("]);
        while self.kind() == Some(Kind::Name) {
            let name = self.name()?;
            let param_type = match self.eat(&[":"]) {
                true => Some(self.type_expression()?),
                false => None,
            };
            if name != "_" && !names.insert(name.clone()) {
                return None;
            }
            parameters.push(Parameter {
                name,
                param_type,
                span: None,
            });
            if self.eat(&[","]) && self.kind() != Some(Kind::Name) {
                return None;
            }
        }
        if brackets {
            self.expect(")")?;
        }
        self.expect(".")?;
        Some(LambdaExpression {
            parameters,
            body: self.expression()?,
            span: None,
        })
    }

    /// `∀a,b∈T,c∈U:body`, `∀x:T→body`, `∀x:T.body`, or `∀x:body` for any `x`.
    fn quantified(&mut self) -> Option<LogicalExpression> {
        let kind = match self.text_at(self.next) {
            "∀" => QuantifierKind::Universal,
            "∃" => QuantifierKind::Existential,
            _ => QuantifierKind::UniqueExistential,
        };
        self.next += 1;
        let mut bound: Vec<(String, Option<String>)> = Vec::new();
        let mut has_type = false;
        loop {
            let first = bound.len();
            bound.push((self.name()?, None));
            while self.eat(&[","]) {
                bound.push((self.name()?, None));
                // Each is a level of the tree, and will hold a copy of the domain.
                if self.depth + bound.len() > MAX_DEPTH {
                    return None;
                }
            }
            let start = self.next + 1;
            let is_member = self.text_at(self.next) == "∈";
            if is_member {
                self.next += 1;
                let may_be_record = self.domain()?;
                // `∀p∈r.items.ok(p)`: is the domain `r` or `r.items`?
                let has_two = self.text_at(self.next + 2) == ".";
                if may_be_record && has_two && self.is_field_not_of(&bound) {
                    return None;
                }
            } else if self.eat(&[":"]) {
                let domain = self.type_atom();
                let is_type =
                    domain.is_some() && ["→", ".", ","].contains(&self.text_at(self.next));
                // `∀p:r.id(p)`: `id` of the record `r`, or a claim for each `p` in `r`?
                // In `∀u:U,r:R.p`, the type of `u` shows that `R` is one.
                let may_be_record = domain.as_ref().is_some_and(may_be_record);
                if is_type && may_be_record && !has_type && self.is_field_not_of(&bound) {
                    return None;
                }
                has_type |= is_type;
                if !is_type {
                    self.next = start;
                    break;
                }
            } else {
                self.expect(".")?;
                break;
            }
            let from = self.tokens[start].span.start;
            let to = self.tokens[self.next - 1].span.end;
            for (_, domain) in &mut bound[first..] {
                *domain = Some(self.text[from..to].to_string());
            }
            if self.eat(&[","]) {
                continue;
            }
            self.eat(if is_member {
                &[":", "."]
            } else {
                &["→", "."]
            })
            .then_some(())?;
            break;
        }
        let repeats = |i: usize| bound[..i].iter().any(|b| b.0 == bound[i].0);
        if self.depth + bound.len() > MAX_DEPTH || (1..bound.len()).any(repeats) {
            return None;
        }
        let mut body = self.expression()?;
        for (variable, domain) in bound.into_iter().rev() {
            body = LogicalExpression::Quantified {
                quantifier: Quantifier {
                    kind: kind.clone(),
                    variable,
                    domain,
                    span: None,
                },
                body: Box::new(body),
            };
        }
        Some(body)
    }

    /// Whether `.name` comes next, touching what it follows, and may be a field: in
    /// `∀x:T.x≡x` it can only be the variable.
    fn is_field_not_of(&self, bound: &[(String, Option<String>)]) -> bool {
        let is_joined = |i: usize| {
            self.tokens
                .get(i)
                .is_some_and(|t| t.span.start == self.tokens[i - 1].span.end)
        };
        self.text_at(self.next) == "."
            && self.kind_at(self.next + 1) == Some(Kind::Name)
            && is_joined(self.next)
            && is_joined(self.next + 1)
            && !bound.iter().any(|b| b.0 == self.text_at(self.next + 1))
    }

    /// What follows `∈` in a binder: a type or a set. Returns whether it is written
    /// as a record may be.
    fn domain(&mut self) -> Option<bool> {
        let start = self.next;
        if let Some(domain) = self.type_atom() {
            if [":", ".", ","].contains(&self.text_at(self.next)) {
                return Some(may_be_record(&domain));
            }
        }
        self.next = start;
        self.additive().map(|_| false)
    }

    // Types, from the loosest level

    /// `A→B`, right-associative
    fn type_expression(&mut self) -> Option<TypeExpression> {
        self.nested(|m| {
            let left = m.type_chain(
                &["|"],
                |m| {
                    m.type_chain(
                        &["⊕"],
                        |m| m.type_chain(&["×", "*"], Self::type_atom, TypeExpression::Product),
                        TypeExpression::DirectSum,
                    )
                },
                TypeExpression::Union,
            )?;
            if !m.eat(&["→", "->"]) {
                return Some(left);
            }
            // `(A,B)→C` takes two arguments, `()→C` none.
            let params = match left {
                TypeExpression::Tuple(items) => items,
                other => vec![other],
            };
            Some(TypeExpression::Function {
                params,
                return_type: Box::new(m.type_expression()?),
            })
        })
        .and_then(not_too_deep)
    }

    fn type_chain(
        &mut self,
        operators: &[&str],
        operand: impl Fn(&mut Self) -> Option<TypeExpression>,
        join: fn(Vec<TypeExpression>) -> TypeExpression,
    ) -> Option<TypeExpression> {
        let mut parts = vec![operand(self)?];
        while self.eat(operators) {
            parts.push(operand(self)?);
        }
        Some(if parts.len() == 1 {
            parts.remove(0)
        } else {
            join(parts)
        })
    }

    fn type_atom(&mut self) -> Option<TypeExpression> {
        self.nested(|m| match m.kind()? {
            Kind::Open('(') => {
                m.next += 1;
                // The arguments of `()→T`
                if m.eat(&[")"]) {
                    let is_argument = matches!(m.text_at(m.next), "→" | "->");
                    return is_argument.then(|| TypeExpression::Tuple(Vec::new()));
                }
                let mut items = m.list(")", Self::type_expression)?;
                Some(if items.len() == 1 {
                    items.remove(0)
                } else {
                    TypeExpression::Tuple(items)
                })
            }
            Kind::Open('⟨') => {
                m.next += 1;
                if m.text_at(m.next + 1) == ":" {
                    return m.record("⟩");
                }
                Some(TypeExpression::Tuple(m.list("⟩", Self::type_expression)?))
            }
            Kind::Open('{') => {
                m.next += 1;
                if m.text_at(m.next + 1) == ":" {
                    let start = m.next;
                    if let Some(refinement) = m.refinement() {
                        return Some(refinement);
                    }
                    m.next = start;
                    return m.record("}");
                }
                // `{ℕ}` is a set of numbers, `{a}` and `{a,b}` list their values.
                if m.kind_at(m.next + 1) == Some(Kind::Close('}')) && m.kind() == Some(Kind::Name) {
                    let start = m.next;
                    let element = m.named_type();
                    m.next = start;
                    // `{ℝ⁺}` is neither.
                    if let TypeExpression::Basic(basic) = element? {
                        if !matches!(basic, BasicType::Custom(_)) {
                            m.next += 2;
                            let element = Box::new(TypeExpression::Basic(basic));
                            return Some(TypeExpression::Set(element));
                        }
                    }
                }
                Some(TypeExpression::Enumeration(m.list("}", Self::value)?))
            }
            Kind::Open('[') => {
                m.next += 1;
                let element = m.type_expression()?;
                m.expect("]")?;
                Some(TypeExpression::Generic {
                    name: "List".to_string(),
                    arguments: vec![element],
                })
            }
            Kind::Name => m.named_type(),
            _ => None,
        })
    }

    /// The rest of `{x:T|condition}`. Its base is one name, since `T|U` is a type,
    /// and since reading a longer one twice, here and as a field, at every level
    /// of nesting would take exponential time.
    fn refinement(&mut self) -> Option<TypeExpression> {
        let variable = self.name()?;
        self.expect(":")?;
        if self.text_at(self.next + 1) != "|" {
            return None;
        }
        let base = Box::new(self.named_type()?);
        self.expect("|")?;
        let condition = Box::new(self.expression()?);
        self.expect("}")?;
        Some(TypeExpression::Refinement {
            variable,
            base,
            condition,
        })
    }

    /// `name:T,…` and then `close`
    fn record(&mut self, close: &str) -> Option<TypeExpression> {
        let fields = self.list(close, |m| {
            let name = m.name()?;
            m.expect(":")?;
            Some((name, m.type_expression()?))
        })?;
        let mut names = HashSet::new();
        let is_distinct = fields.iter().all(|(name, _)| names.insert(name.as_str()));
        is_distinct.then_some(TypeExpression::Record(fields))
    }

    /// A value of an enumeration: a name, a literal or a symbol.
    fn value(&mut self) -> Option<String> {
        let is_value = match self.kind()? {
            Kind::Name | Kind::Literal => true,
            Kind::Infix | Kind::Prefix | Kind::Either | Kind::Lambda => {
                matches!(
                    self.kind_at(self.next + 1),
                    Some(Kind::Comma | Kind::Close('}'))
                )
            }
            _ => false,
        };
        self.next += 1;
        is_value.then(|| self.text_at(self.next - 1).to_string())
    }

    fn named_type(&mut self) -> Option<TypeExpression> {
        let name = self.name()?;
        if name == "𝒫" {
            self.expect("(")?;
            let element = self.type_expression()?;
            self.expect(")")?;
            return Some(TypeExpression::Set(Box::new(element)));
        }
        let basic = match name.as_str() {
            "ℕ" | "Natural" => BasicType::Natural,
            "ℤ" | "Integer" => BasicType::Integer,
            "ℚ" => BasicType::Rational,
            "ℝ" | "Real" => BasicType::Real,
            "ℂ" => BasicType::Complex,
            "𝔹" | "Boolean" => BasicType::Boolean,
            "𝕊" | "String" => BasicType::String,
            "Symbol" => BasicType::Symbol,
            "ℝⁿ" => BasicType::RealVector,
            _ => {
                let (base, exponent) = split_exponent(&name)?;
                match exponent {
                    Some(exponent) if base == "ℝ" => vector_space(exponent)?,
                    // `ℝ⁺` and `𝔹⁸`: a part or a power of a type, not a type's name.
                    _ if exponent.is_some() || name.starts_with(is_built_in_letter) => return None,
                    _ => BasicType::Custom(name),
                }
            }
        };
        if basic == BasicType::Real && self.eat(&["^"]) {
            // Not any expression: a caller may read a type twice, and one that holds
            // an expression that holds a type would take exponential time.
            if self.eat(&["n"]) {
                return Some(TypeExpression::Basic(BasicType::RealVector));
            }
            let dimension = ConstantValue::Number(self.number()?);
            let space = vector_space(LogicalExpression::Constant(dimension))?;
            return Some(TypeExpression::Basic(space));
        }
        let named = TypeExpression::Basic(basic);
        if !self.touches() {
            return Some(named);
        }
        match (self.kind(), named) {
            (Some(Kind::Open('[')), element) => {
                self.next += 1;
                let size = self.text_at(self.next).parse().ok()?;
                self.next += 1;
                self.expect("]")?;
                Some(TypeExpression::Array {
                    element: Box::new(element),
                    size,
                })
            }
            (Some(Kind::Open('⟨')), TypeExpression::Basic(BasicType::Custom(name))) => {
                self.next += 1;
                Some(TypeExpression::Generic {
                    name,
                    arguments: self.list("⟩", Self::type_expression)?,
                })
            }
            // `Won(Player)`, `T?`
            (Some(Kind::Open(_) | Kind::Postfix), _) => None,
            (_, named) => Some(named),
        }
    }
}

/// `r` or `r[1]`, which name a type or a value.
fn may_be_record(domain: &TypeExpression) -> bool {
    match domain {
        TypeExpression::Basic(BasicType::Custom(_)) => true,
        TypeExpression::Array { element, .. } => may_be_record(element),
        _ => false,
    }
}

fn is_built_in_letter(c: char) -> bool {
    matches!(c, 'ℕ' | 'ℤ' | 'ℚ' | 'ℝ' | 'ℂ' | '𝔹' | '𝕊')
}

fn vector_space(dimension: LogicalExpression) -> Option<BasicType> {
    match dimension {
        LogicalExpression::Constant(ConstantValue::Number(n))
            if n >= 1.0 && n.fract() == 0.0 && n <= f64::from(u32::MAX) =>
        {
            Some(BasicType::VectorSpace(n as usize))
        }
        _ => None,
    }
}

enum Comparison {
    Operator(BinaryOperator),
    Member,
    NotMember,
    /// `a⊇b`, which is `b⊆a`
    Superset,
}

fn comparison(symbol: &str) -> Option<Comparison> {
    Some(Comparison::Operator(match symbol {
        "≡" | "==" => BinaryOperator::Equivalence,
        "=" => BinaryOperator::Equals,
        "≠" | "≢" | "!=" => BinaryOperator::NotEquals,
        "<" => BinaryOperator::LessThan,
        "≤" | "<=" => BinaryOperator::LessEqual,
        ">" => BinaryOperator::GreaterThan,
        "≥" | ">=" => BinaryOperator::GreaterEqual,
        "⊆" => BinaryOperator::Subset,
        "⊇" => return Some(Comparison::Superset),
        "∈" => return Some(Comparison::Member),
        "∉" => return Some(Comparison::NotMember),
        _ => return None,
    }))
}

#[cfg(test)]
mod tests;
