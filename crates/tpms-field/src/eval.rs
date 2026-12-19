// SPDX-License-Identifier: Apache-2.0

//! Scalar and batched evaluators over a hash-consed expression arena.
//!
//! Both evaluators walk every node from index 0 through the root in topological
//! order. Arithmetic is plain non-fused `f64` in that fixed order, so repeated
//! evaluations produce identical bits.

use std::fmt;

use crate::arena::{Arena, Axis, ExprId, Node, ParamId};

/// Error returned when an expression cannot be evaluated.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EvalError {
    /// An expression id does not refer to a node in the arena.
    UnknownExpr(ExprId),
    /// A parameter node refers to a parameter with no value in the supplied table.
    UnknownParam(ParamId),
    /// The output slice length differs from the number of input points.
    OutputLength {
        /// Number of input points.
        expected: usize,
        /// Length of the supplied output slice.
        actual: usize,
    },
}

impl fmt::Display for EvalError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownExpr(id) => {
                write!(f, "expression id {} is not in the arena", id.index())
            }
            Self::UnknownParam(id) => write!(f, "parameter {} has no value", id.index()),
            Self::OutputLength { expected, actual } => {
                write!(
                    f,
                    "output length {actual} does not match {expected} input points"
                )
            }
        }
    }
}

impl std::error::Error for EvalError {}

/// Reusable scalar evaluator with an internal value buffer.
#[derive(Debug, Default)]
pub struct ScalarEvaluator {
    values: Vec<f64>,
}

impl ScalarEvaluator {
    /// Creates an evaluator with an empty value buffer.
    pub fn new() -> Self {
        Self::default()
    }

    /// Evaluates `root` at `point`, reading parameters by [`ParamId::index`].
    ///
    /// Returns [`EvalError::UnknownExpr`] if `root` or one of its operands is not
    /// in `arena`, and [`EvalError::UnknownParam`] if a parameter node needs a
    /// value beyond the end of `params`.
    pub fn eval(
        &mut self,
        arena: &Arena,
        root: ExprId,
        point: [f64; 3],
        params: &[f64],
    ) -> Result<f64, EvalError> {
        evaluate(arena, root, point, params, &mut self.values)
    }
}

/// Reusable batched evaluator for arrays of points.
#[derive(Debug, Default)]
pub struct BatchedEvaluator {
    values: Vec<f64>,
}

impl BatchedEvaluator {
    /// Creates an evaluator with an empty value buffer.
    pub fn new() -> Self {
        Self::default()
    }

    /// Evaluates `root` at every point and writes the results into `out`.
    ///
    /// `out` must have the same length as `points`. Each point is evaluated
    /// exactly like [`ScalarEvaluator::eval`]. On error, `out` may be partially
    /// written.
    pub fn eval(
        &mut self,
        arena: &Arena,
        root: ExprId,
        points: &[[f64; 3]],
        params: &[f64],
        out: &mut [f64],
    ) -> Result<(), EvalError> {
        if points.len() != out.len() {
            return Err(EvalError::OutputLength {
                expected: points.len(),
                actual: out.len(),
            });
        }
        for (point, slot) in points.iter().zip(out.iter_mut()) {
            *slot = evaluate(arena, root, *point, params, &mut self.values)?;
        }
        Ok(())
    }
}

/// Reads the value of an operand already computed earlier in `values`.
fn operand(values: &[f64], id: ExprId) -> Result<f64, EvalError> {
    values
        .get(id.index())
        .copied()
        .ok_or(EvalError::UnknownExpr(id))
}

/// Evaluates `root` into `values`, reusing the buffer.
fn evaluate(
    arena: &Arena,
    root: ExprId,
    point: [f64; 3],
    params: &[f64],
    values: &mut Vec<f64>,
) -> Result<f64, EvalError> {
    let prefix = arena
        .nodes()
        .get(..=root.index())
        .ok_or(EvalError::UnknownExpr(root))?;
    values.clear();
    values.reserve(prefix.len());
    for node in prefix {
        let value = match *node {
            Node::Const(bits) => f64::from_bits(bits),
            Node::Var(axis) => match axis {
                Axis::X => point[0],
                Axis::Y => point[1],
                Axis::Z => point[2],
            },
            Node::Param(id) => *params.get(id.index()).ok_or(EvalError::UnknownParam(id))?,
            Node::Add(lhs, rhs) => operand(values, lhs)? + operand(values, rhs)?,
            Node::Mul(lhs, rhs) => operand(values, lhs)? * operand(values, rhs)?,
            Node::Neg(value) => -operand(values, value)?,
            Node::Powi(base, exponent) => operand(values, base)?.powi(exponent),
            Node::Sin(value) => operand(values, value)?.sin(),
            Node::Cos(value) => operand(values, value)?.cos(),
            Node::Exp(value) => operand(values, value)?.exp(),
            Node::Abs(value) => operand(values, value)?.abs(),
            Node::Sign(value) => crate::arena::sign_or_zero(operand(values, value)?),
            Node::Min(lhs, rhs) => operand(values, lhs)?.min(operand(values, rhs)?),
            Node::Max(lhs, rhs) => operand(values, lhs)?.max(operand(values, rhs)?),
        };
        values.push(value);
    }
    values.last().copied().ok_or(EvalError::UnknownExpr(root))
}
