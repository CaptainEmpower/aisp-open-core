//! How deep a model is, counted as the nested brackets of its JSON form.
//!
//! `Drop`, `Clone`, `==` and serialization recurse once or more per level, so
//! this, not the nesting of the source, is what must be bounded.

use crate::ast::canonical::{LambdaExpression, LogicalExpression, TypeExpression};

pub(super) trait Levels {
    fn levels(&self) -> usize;
}

fn deepest<'a, T: Levels + 'a>(items: impl IntoIterator<Item = &'a T>) -> usize {
    items.into_iter().map(Levels::levels).max().unwrap_or(0)
}

/// A definition's name and value
impl<T: Levels> Levels for (String, T) {
    fn levels(&self) -> usize {
        self.1.levels()
    }
}

/// A name, a constant, or the fixed part of a node such as its quantifier.
const LEAF: usize = 3;

impl Levels for LogicalExpression {
    fn levels(&self) -> usize {
        let inner = match self {
            Self::Variable(_) | Self::Constant(_) | Self::Raw(_) => 0,
            Self::Binary { left, right, .. } => 2 + left.levels().max(right.levels()),
            Self::Unary { operand, .. } | Self::Temporal { operand, .. } => 2 + operand.levels(),
            Self::Application {
                function,
                arguments,
            } => (2 + function.levels()).max(3 + deepest(arguments)),
            Self::Quantified { body, .. } => 2 + body.levels(),
            Self::Lambda(lambda) => 1 + lambda.levels(),
            Self::Conditional {
                condition,
                then,
                otherwise,
            } => 2 + deepest([&**condition, &**then, &**otherwise]),
            Self::Case(branches) => 3 + deepest(branches.iter().flat_map(|(c, v)| [c, v])),
            Self::Field { record, .. } => 2 + record.levels(),
            Self::Index {
                collection,
                indexes,
            } => (2 + collection.levels()).max(3 + deepest(indexes)),
            Self::Tuple(items) | Self::List(items) | Self::Set(items) => 2 + deepest(items),
            Self::Comprehension { element, condition } => {
                2 + element.levels().max(condition.levels())
            }
            Self::Membership { element, set } => 2 + element.levels().max(set.levels()),
        };
        inner.max(LEAF)
    }
}

impl Levels for LambdaExpression {
    fn levels(&self) -> usize {
        let types = self.parameters.iter().filter_map(|p| p.param_type.as_ref());
        (1 + self.body.levels()).max(3 + deepest(types))
    }
}

impl Levels for TypeExpression {
    fn levels(&self) -> usize {
        let inner = match self {
            Self::Basic(_) | Self::Enumeration(_) | Self::Constant(_) => 0,
            Self::Set(element) => 1 + element.levels(),
            Self::Union(items)
            | Self::Product(items)
            | Self::Tuple(items)
            | Self::DirectSum(items) => 2 + deepest(items),
            Self::Function {
                params,
                return_type,
            } => (3 + deepest(params)).max(2 + return_type.levels()),
            Self::Record(fields) => 3 + deepest(fields.iter().map(|(_, t)| t)),
            Self::Refinement {
                base, condition, ..
            } => 2 + base.levels().max(condition.levels()),
            Self::Array { element, .. } => 2 + element.levels(),
            Self::Generic { arguments, .. } => 3 + deepest(arguments),
        };
        inner.max(LEAF)
    }
}
