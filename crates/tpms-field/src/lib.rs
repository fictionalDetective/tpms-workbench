// SPDX-License-Identifier: Apache-2.0

//! Field AST, parser, symmetries, evaluation and gradients.
//!
//! P1-01 provides the hash-consed expression [`Arena`] and the scalar and batched
//! evaluators ([`ScalarEvaluator`], [`BatchedEvaluator`]); P1-02 adds symbolic
//! differentiation ([`Arena::differentiate`], [`Arena::gradient_roots`]) and
//! algebraic simplification ([`Arena::simplify`]).

mod arena;
mod eval;
mod gradient;

pub use arena::{Arena, Axis, ExprId, Node, ParamId};
pub use eval::{BatchedEvaluator, EvalError, ScalarEvaluator};
pub use gradient::ExprError;
