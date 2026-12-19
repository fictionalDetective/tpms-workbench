// SPDX-License-Identifier: Apache-2.0

//! Field AST, parser, symmetries, evaluation and gradients.
//!
//! P1-01 provides the hash-consed expression [`Arena`] and the scalar and batched
//! evaluators ([`ScalarEvaluator`], [`BatchedEvaluator`]).

mod arena;
mod eval;

pub use arena::{Arena, Axis, ExprId, Node, ParamId};
pub use eval::{BatchedEvaluator, EvalError, ScalarEvaluator};
