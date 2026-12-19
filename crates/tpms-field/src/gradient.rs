// SPDX-License-Identifier: Apache-2.0

//! Symbolic differentiation and algebraic simplification over the arena.
//!
//! Differentiation walks the arena prefix `0..=root` once (index order is
//! topological), builds a raw derivative with the rules of guide §18.3 and then
//! simplifies it. Abs, min, max and sign use a sub-gradient: `sign(0) = 0`, so
//! `d|a| = 0` at `a = 0`, and a tie in `min`/`max` gives the average of the two
//! derivatives. A `sign` node exists for exactly this purpose.

use std::fmt;

use crate::arena::{Arena, Axis, ExprId, Node, sign_or_zero};

/// Error returned by differentiation and simplification.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExprError {
    /// The expression id does not refer to a node in this arena.
    UnknownExpr(ExprId),
    /// Differentiating `base^exponent` would need `exponent - 1`, which is not
    /// representable as an `i32`.
    ExponentOutOfRange(i32),
}

impl fmt::Display for ExprError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownExpr(id) => {
                write!(f, "expression id {} is not in the arena", id.index())
            }
            Self::ExponentOutOfRange(exponent) => {
                write!(f, "exponent {exponent} cannot be differentiated in i32")
            }
        }
    }
}

impl std::error::Error for ExprError {}

impl Arena {
    /// Differentiates `root` with respect to `axis` and returns a simplified root.
    ///
    /// The derivative is built in one topological pass and then passed through
    /// [`Arena::simplify`]. Calling this twice returns the same id and leaves the
    /// arena unchanged after the first call.
    pub fn differentiate(&mut self, root: ExprId, axis: Axis) -> Result<ExprId, ExprError> {
        let nodes = self.prefix(root)?;
        let mut derivatives = Vec::with_capacity(nodes.len());
        for node in nodes {
            let derivative = self.differentiate_node(node, &derivatives, axis)?;
            derivatives.push(derivative);
        }
        let raw = derivatives
            .get(root.index())
            .copied()
            .ok_or(ExprError::UnknownExpr(root))?;
        self.simplify(raw)
    }

    /// Returns the three partial derivatives in `X`, `Y`, `Z` order.
    pub fn gradient_roots(&mut self, root: ExprId) -> Result<[ExprId; 3], ExprError> {
        let dx = self.differentiate(root, Axis::X)?;
        let dy = self.differentiate(root, Axis::Y)?;
        let dz = self.differentiate(root, Axis::Z)?;
        Ok([dx, dy, dz])
    }

    /// Simplifies constants and the identities `0 + a = a`, `a + 0 = a`,
    /// `1 * a = a`, `a * 1 = a`, `0 * a = 0`, `a * 0 = 0`, plus `-(-a) = a`,
    /// `a^0 = 1`, `a^1 = a`, `min(a, a) = a`, `max(a, a) = a` and constant folding.
    pub fn simplify(&mut self, root: ExprId) -> Result<ExprId, ExprError> {
        let nodes = self.prefix(root)?;
        let mut simplified = Vec::with_capacity(nodes.len());
        for (index, node) in nodes.into_iter().enumerate() {
            let original = ExprId::from_index(index);
            let id = self.simplify_node(original, node, &simplified)?;
            simplified.push(id);
        }
        simplified
            .get(root.index())
            .copied()
            .ok_or(ExprError::UnknownExpr(root))
    }

    /// Clones the arena prefix `0..=root`, or reports an out-of-range root.
    fn prefix(&self, root: ExprId) -> Result<Vec<Node>, ExprError> {
        let prefix = self
            .nodes()
            .get(..=root.index())
            .ok_or(ExprError::UnknownExpr(root))?;
        Ok(prefix.to_vec())
    }

    /// Returns the constant value of `id`, if it is a `Const` node.
    fn constant_value(&self, id: ExprId) -> Option<f64> {
        match self.node(id) {
            Some(Node::Const(bits)) => Some(f64::from_bits(*bits)),
            _ => None,
        }
    }

    /// Builds the derivative of one node from the derivatives of its children.
    fn differentiate_node(
        &mut self,
        node: Node,
        derivatives: &[ExprId],
        axis: Axis,
    ) -> Result<ExprId, ExprError> {
        let zero = self.constant(0.0);
        let one = self.constant(1.0);
        match node {
            Node::Const(_) | Node::Param(_) | Node::Sign(_) => Ok(zero),
            Node::Var(var_axis) => Ok(if var_axis == axis { one } else { zero }),
            Node::Add(lhs, rhs) => {
                let dl = child(derivatives, lhs)?;
                let dr = child(derivatives, rhs)?;
                Ok(self.add(dl, dr))
            }
            Node::Mul(lhs, rhs) => {
                let dl = child(derivatives, lhs)?;
                let dr = child(derivatives, rhs)?;
                let left = self.mul(dl, rhs);
                let right = self.mul(lhs, dr);
                Ok(self.add(left, right))
            }
            Node::Neg(value) => {
                let derivative = child(derivatives, value)?;
                Ok(self.neg(derivative))
            }
            Node::Powi(base, exponent) => {
                let derivative = child(derivatives, base)?;
                if exponent == 0 {
                    return Ok(zero);
                }
                let lowered = exponent
                    .checked_sub(1)
                    .ok_or(ExprError::ExponentOutOfRange(exponent))?;
                let power = self.powi(base, lowered);
                let factor = self.constant(f64::from(exponent));
                let scaled = self.mul(factor, power);
                Ok(self.mul(scaled, derivative))
            }
            Node::Sin(value) => {
                let derivative = child(derivatives, value)?;
                let cosine = self.cos(value);
                Ok(self.mul(cosine, derivative))
            }
            Node::Cos(value) => {
                let derivative = child(derivatives, value)?;
                let sine = self.sin(value);
                let product = self.mul(sine, derivative);
                Ok(self.neg(product))
            }
            Node::Exp(value) => {
                let derivative = child(derivatives, value)?;
                let exponential = self.exp(value);
                Ok(self.mul(exponential, derivative))
            }
            Node::Abs(value) => {
                let derivative = child(derivatives, value)?;
                let sign = self.sign(value);
                Ok(self.mul(sign, derivative))
            }
            Node::Min(lhs, rhs) => self.differentiate_minmax(lhs, rhs, derivatives, false),
            Node::Max(lhs, rhs) => self.differentiate_minmax(lhs, rhs, derivatives, true),
        }
    }

    /// Sub-gradient of `min`/`max`: the average derivative at a tie.
    fn differentiate_minmax(
        &mut self,
        lhs: ExprId,
        rhs: ExprId,
        derivatives: &[ExprId],
        is_max: bool,
    ) -> Result<ExprId, ExprError> {
        let dl = child(derivatives, lhs)?;
        let dr = child(derivatives, rhs)?;
        let neg_rhs = self.neg(rhs);
        let difference = self.add(lhs, neg_rhs);
        let sign = self.sign(difference);
        let sum = self.add(dl, dr);
        let neg_dr = self.neg(dr);
        let delta = self.add(dl, neg_dr);
        let term = self.mul(sign, delta);
        let signed = if is_max {
            self.add(sum, term)
        } else {
            let neg_term = self.neg(term);
            self.add(sum, neg_term)
        };
        let half = self.constant(0.5);
        Ok(self.mul(half, signed))
    }

    /// Simplifies one node, given the simplified ids of its children.
    fn simplify_node(
        &mut self,
        original: ExprId,
        node: Node,
        simplified: &[ExprId],
    ) -> Result<ExprId, ExprError> {
        match node {
            Node::Const(_) | Node::Var(_) | Node::Param(_) => Ok(original),
            Node::Add(lhs, rhs) => {
                let lhs = child(simplified, lhs)?;
                let rhs = child(simplified, rhs)?;
                Ok(self.simplify_add(lhs, rhs))
            }
            Node::Mul(lhs, rhs) => {
                let lhs = child(simplified, lhs)?;
                let rhs = child(simplified, rhs)?;
                Ok(self.simplify_mul(lhs, rhs))
            }
            Node::Neg(value) => {
                let value = child(simplified, value)?;
                if let Some(constant) = self.constant_value(value) {
                    return Ok(self.constant(-constant));
                }
                if let Some(Node::Neg(inner)) = self.node(value) {
                    return Ok(*inner);
                }
                Ok(self.neg(value))
            }
            Node::Powi(base, exponent) => {
                let base = child(simplified, base)?;
                Ok(self.simplify_powi(base, exponent))
            }
            Node::Sin(value) => {
                let value = child(simplified, value)?;
                if let Some(constant) = self.constant_value(value) {
                    return Ok(self.constant(constant.sin()));
                }
                Ok(self.sin(value))
            }
            Node::Cos(value) => {
                let value = child(simplified, value)?;
                if let Some(constant) = self.constant_value(value) {
                    return Ok(self.constant(constant.cos()));
                }
                Ok(self.cos(value))
            }
            Node::Exp(value) => {
                let value = child(simplified, value)?;
                if let Some(constant) = self.constant_value(value) {
                    return Ok(self.constant(constant.exp()));
                }
                Ok(self.exp(value))
            }
            Node::Abs(value) => {
                let value = child(simplified, value)?;
                if let Some(constant) = self.constant_value(value) {
                    return Ok(self.constant(constant.abs()));
                }
                Ok(self.abs(value))
            }
            Node::Sign(value) => {
                let value = child(simplified, value)?;
                if let Some(constant) = self.constant_value(value) {
                    return Ok(self.constant(sign_or_zero(constant)));
                }
                Ok(self.sign(value))
            }
            Node::Min(lhs, rhs) => {
                let lhs = child(simplified, lhs)?;
                let rhs = child(simplified, rhs)?;
                if let (Some(a), Some(b)) = (self.constant_value(lhs), self.constant_value(rhs)) {
                    return Ok(self.constant(a.min(b)));
                }
                if lhs == rhs {
                    return Ok(lhs);
                }
                Ok(self.min(lhs, rhs))
            }
            Node::Max(lhs, rhs) => {
                let lhs = child(simplified, lhs)?;
                let rhs = child(simplified, rhs)?;
                if let (Some(a), Some(b)) = (self.constant_value(lhs), self.constant_value(rhs)) {
                    return Ok(self.constant(a.max(b)));
                }
                if lhs == rhs {
                    return Ok(lhs);
                }
                Ok(self.max(lhs, rhs))
            }
        }
    }

    /// Simplifies an addition of two already-simplified operands.
    fn simplify_add(&mut self, lhs: ExprId, rhs: ExprId) -> ExprId {
        if let (Some(a), Some(b)) = (self.constant_value(lhs), self.constant_value(rhs)) {
            return self.constant(a + b);
        }
        let zero = self.constant(0.0);
        if lhs == zero {
            return rhs;
        }
        if rhs == zero {
            return lhs;
        }
        self.add(lhs, rhs)
    }

    /// Simplifies a multiplication of two already-simplified operands.
    fn simplify_mul(&mut self, lhs: ExprId, rhs: ExprId) -> ExprId {
        if let (Some(a), Some(b)) = (self.constant_value(lhs), self.constant_value(rhs)) {
            return self.constant(a * b);
        }
        let zero = self.constant(0.0);
        if lhs == zero || rhs == zero {
            return zero;
        }
        let one = self.constant(1.0);
        if lhs == one {
            return rhs;
        }
        if rhs == one {
            return lhs;
        }
        self.mul(lhs, rhs)
    }

    /// Simplifies an integer power with an already-simplified base.
    fn simplify_powi(&mut self, base: ExprId, exponent: i32) -> ExprId {
        if exponent == 0 {
            return self.constant(1.0);
        }
        if exponent == 1 {
            return base;
        }
        if let Some(constant) = self.constant_value(base) {
            return self.constant(constant.powi(exponent));
        }
        self.powi(base, exponent)
    }
}

/// Reads a child's id from the derivative/simplified table.
fn child(table: &[ExprId], id: ExprId) -> Result<ExprId, ExprError> {
    table
        .get(id.index())
        .copied()
        .ok_or(ExprError::UnknownExpr(id))
}
