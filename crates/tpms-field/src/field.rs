// SPDX-License-Identifier: Apache-2.0

//! Minimal owned field view for scalar evaluation and gradient-based projection.
//!
//! [`Field`] wraps an [`Arena`], one field root, its three symbolic gradient
//! roots and the parameter values used by evaluation. It is intentionally smaller
//! than the guide section 20 sketch: parsing, preset construction, content hashing
//! and WGSL emission remain separate future additions (decisions D-012, D-015).

use crate::arena::{Arena, ExprId};
use crate::eval::{EvalError, ScalarEvaluator};
use crate::gradient::ExprError;

/// An owned expression field with precomputed symbolic gradient roots.
///
/// The field keeps its own [`Arena`] containing the field root followed by the
/// simplified `X`, `Y` and `Z` gradient roots. Evaluation uses the stored
/// parameter values by [`crate::ParamId`] index.
#[derive(Debug)]
pub struct Field {
    arena: Arena,
    root: ExprId,
    gradient_roots: [ExprId; 3],
    params: Vec<f64>,
}

impl Field {
    /// Wraps `root` in `arena` and computes its three symbolic gradient roots.
    ///
    /// Returns [`ExprError::UnknownExpr`] if `root` is not in `arena`, or
    /// [`ExprError::ExponentOutOfRange`] if differentiation meets an `i32::MIN`
    /// power exponent. Missing parameter values are not an error here; they are
    /// reported by [`Field::eval`], [`Field::grad`] and their `_with` variants.
    pub fn new(mut arena: Arena, root: ExprId, params: Vec<f64>) -> Result<Self, ExprError> {
        let gradient_roots = arena.gradient_roots(root)?;
        Ok(Self {
            arena,
            root,
            gradient_roots,
            params,
        })
    }

    /// Returns the arena containing the field and its gradient roots.
    pub fn arena(&self) -> &Arena {
        &self.arena
    }

    /// Returns the field root expression id.
    pub fn root(&self) -> ExprId {
        self.root
    }

    /// Returns the `X`, `Y`, `Z` gradient roots in axis order.
    pub fn gradient_roots(&self) -> [ExprId; 3] {
        self.gradient_roots
    }

    /// Returns the parameter values used by evaluation, indexed by `ParamId`.
    pub fn params(&self) -> &[f64] {
        &self.params
    }

    /// Evaluates the field at `point` with a fresh evaluator buffer.
    pub fn eval(&self, point: [f64; 3]) -> Result<f64, EvalError> {
        let mut evaluator = ScalarEvaluator::new();
        self.eval_with(&mut evaluator, point)
    }

    /// Evaluates the field gradient at `point` with a fresh evaluator buffer.
    pub fn grad(&self, point: [f64; 3]) -> Result<[f64; 3], EvalError> {
        let mut evaluator = ScalarEvaluator::new();
        self.grad_with(&mut evaluator, point)
    }

    /// Evaluates the field at `point`, reusing `evaluator`'s value buffer.
    pub fn eval_with(
        &self,
        evaluator: &mut ScalarEvaluator,
        point: [f64; 3],
    ) -> Result<f64, EvalError> {
        evaluator.eval(&self.arena, self.root, point, &self.params)
    }

    /// Evaluates the field gradient at `point`, reusing `evaluator`'s buffer.
    ///
    /// Runs the `X`, `Y` and `Z` gradient roots in axis order and returns their
    /// values. Any evaluation error from any axis is returned unchanged.
    pub fn grad_with(
        &self,
        evaluator: &mut ScalarEvaluator,
        point: [f64; 3],
    ) -> Result<[f64; 3], EvalError> {
        let [gx, gy, gz] = self.gradient_roots;
        let x = evaluator.eval(&self.arena, gx, point, &self.params)?;
        let y = evaluator.eval(&self.arena, gy, point, &self.params)?;
        let z = evaluator.eval(&self.arena, gz, point, &self.params)?;
        Ok([x, y, z])
    }
}
