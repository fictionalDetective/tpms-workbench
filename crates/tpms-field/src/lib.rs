// SPDX-License-Identifier: Apache-2.0

//! Field AST, parser, presets, evaluators and gradients.
//!
//! P1-01 provides the hash-consed expression [`Arena`] and the scalar and batched
//! evaluators ([`ScalarEvaluator`], [`BatchedEvaluator`]); P1-02 adds symbolic
//! differentiation ([`Arena::differentiate`], [`Arena::gradient_roots`]) and
//! algebraic simplification ([`Arena::simplify`]); P1-03 adds the formula
//! [`parse`] function with byte [`Span`]s and [`ParseError`]; P1-04 adds the
//! four [`Preset`] families and the formula [`print_expression`] printer.

mod arena;
mod eval;
mod gradient;
mod parse;
mod preset;
mod printer;

pub use arena::{Arena, Axis, ExprId, Node, ParamId};
pub use eval::{BatchedEvaluator, EvalError, ScalarEvaluator};
pub use gradient::ExprError;
pub use parse::{ParseError, ParsedExpression, Span, parse};
pub use preset::Preset;
pub use printer::{PrintError, print_expression};
