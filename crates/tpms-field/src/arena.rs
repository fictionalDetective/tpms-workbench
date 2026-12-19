// SPDX-License-Identifier: Apache-2.0

//! Hash-consed expression arena: ids, nodes and the intern table.

use std::collections::HashMap;

/// Index of an expression node inside an [`Arena`].
///
/// Ids are only valid for the arena that produced them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ExprId(u32);

impl ExprId {
    /// Returns the zero-based node index in the owning arena.
    pub fn index(self) -> usize {
        self.0 as usize
    }

    /// Builds an id from a known-valid arena index (crate-internal).
    pub(crate) fn from_index(index: usize) -> Self {
        Self(u32::try_from(index).unwrap_or(u32::MAX))
    }
}

/// Identifier of a named user parameter, assigned by the caller.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ParamId(u32);

impl ParamId {
    /// Creates a parameter identifier from its zero-based table index.
    pub const fn new(index: u32) -> Self {
        Self(index)
    }

    /// Returns the zero-based table index of the parameter.
    pub fn index(self) -> usize {
        self.0 as usize
    }
}

/// One of the three phase-coordinate axes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Axis {
    /// The `X` axis.
    X,
    /// The `Y` axis.
    Y,
    /// The `Z` axis.
    Z,
}

/// Sign with `0` at both zeros and NaN for NaN, used by evaluation and
/// differentiation.
pub(crate) fn sign_or_zero(value: f64) -> f64 {
    if value == 0.0 { 0.0 } else { value.signum() }
}

/// One node of the expression DAG.
///
/// `Const` stores the IEEE-754 bit pattern of an `f64`, so nodes can be compared
/// and hashed exactly (including `-0.0` and NaN payloads).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Node {
    /// A constant `f64`, stored as its bit pattern.
    Const(u64),
    /// A phase variable (`X`, `Y` or `Z`).
    Var(Axis),
    /// A named user parameter.
    Param(ParamId),
    /// Sum of two expressions.
    Add(ExprId, ExprId),
    /// Product of two expressions.
    Mul(ExprId, ExprId),
    /// Arithmetic negation.
    Neg(ExprId),
    /// Integer power `base^exponent`.
    Powi(ExprId, i32),
    /// Sine.
    Sin(ExprId),
    /// Cosine.
    Cos(ExprId),
    /// Exponential.
    Exp(ExprId),
    /// Absolute value.
    Abs(ExprId),
    /// Sign: `-1`, `0` or `1` (`0` at both zeros, NaN for NaN).
    Sign(ExprId),
    /// Minimum of two expressions (`f64::min` semantics).
    Min(ExprId, ExprId),
    /// Maximum of two expressions (`f64::max` semantics).
    Max(ExprId, ExprId),
}

/// Hash-consed arena of expression nodes.
///
/// Nodes are stored in creation order, which is topological: every child has a
/// smaller [`ExprId`] than its parent. Interning the same node again returns
/// the existing id and leaves the arena unchanged.
#[derive(Debug, Default)]
pub struct Arena {
    nodes: Vec<Node>,
    intern: HashMap<Node, ExprId>,
}

impl Arena {
    /// Creates an empty arena.
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns the number of distinct nodes in the arena.
    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    /// Returns `true` if the arena contains no nodes.
    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    /// Returns the node for `id`, or `None` if `id` is outside this arena.
    pub fn node(&self, id: ExprId) -> Option<&Node> {
        self.nodes.get(id.index())
    }

    /// Returns all nodes in topological (creation) order.
    pub fn nodes(&self) -> &[Node] {
        &self.nodes
    }

    /// Interns a constant `f64` by its bit pattern.
    pub fn constant(&mut self, value: f64) -> ExprId {
        self.intern(Node::Const(value.to_bits()))
    }

    /// Interns a phase variable.
    pub fn var(&mut self, axis: Axis) -> ExprId {
        self.intern(Node::Var(axis))
    }

    /// Interns a named user parameter.
    pub fn param(&mut self, param: ParamId) -> ExprId {
        self.intern(Node::Param(param))
    }

    /// Interns the sum `lhs + rhs`.
    pub fn add(&mut self, lhs: ExprId, rhs: ExprId) -> ExprId {
        self.intern(Node::Add(lhs, rhs))
    }

    /// Interns the product `lhs * rhs`.
    pub fn mul(&mut self, lhs: ExprId, rhs: ExprId) -> ExprId {
        self.intern(Node::Mul(lhs, rhs))
    }

    /// Interns the negation `-value`.
    pub fn neg(&mut self, value: ExprId) -> ExprId {
        self.intern(Node::Neg(value))
    }

    /// Interns the integer power `base^exponent`.
    pub fn powi(&mut self, base: ExprId, exponent: i32) -> ExprId {
        self.intern(Node::Powi(base, exponent))
    }

    /// Interns the sine of `value`.
    pub fn sin(&mut self, value: ExprId) -> ExprId {
        self.intern(Node::Sin(value))
    }

    /// Interns the cosine of `value`.
    pub fn cos(&mut self, value: ExprId) -> ExprId {
        self.intern(Node::Cos(value))
    }

    /// Interns the exponential of `value`.
    pub fn exp(&mut self, value: ExprId) -> ExprId {
        self.intern(Node::Exp(value))
    }

    /// Interns the absolute value of `value`.
    pub fn abs(&mut self, value: ExprId) -> ExprId {
        self.intern(Node::Abs(value))
    }

    /// Interns the sign of `value` (`-1`, `0` or `1`; `0` at zero).
    pub fn sign(&mut self, value: ExprId) -> ExprId {
        self.intern(Node::Sign(value))
    }

    /// Interns the minimum `min(lhs, rhs)`.
    pub fn min(&mut self, lhs: ExprId, rhs: ExprId) -> ExprId {
        self.intern(Node::Min(lhs, rhs))
    }

    /// Interns the maximum `max(lhs, rhs)`.
    pub fn max(&mut self, lhs: ExprId, rhs: ExprId) -> ExprId {
        self.intern(Node::Max(lhs, rhs))
    }

    /// Returns the existing id for `node`, or appends it and records its id.
    fn intern(&mut self, node: Node) -> ExprId {
        if let Some(&id) = self.intern.get(&node) {
            return id;
        }
        let Ok(index) = u32::try_from(self.nodes.len()) else {
            panic!("expression arena exceeds u32::MAX nodes");
        };
        let id = ExprId(index);
        self.nodes.push(node);
        self.intern.insert(node, id);
        id
    }
}
