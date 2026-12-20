// SPDX-License-Identifier: Apache-2.0

//! Deterministic expression printer in the formula grammar.
//!
//! The printer walks the arena iteratively and adds parentheses only where the
//! grammar would otherwise parse a different tree. Output uses explicit `*`
//! (decision D-005) and the lowercase phase variables `x`, `y`, `z`. Constants
//! must be finite and non-negative because the parser has no negative numeric
//! literal: a negative number is the `Neg` node around a positive literal. The
//! [`Node::Sign`] node has no formula spelling yet and is reported as an error.

use std::fmt;

use crate::arena::{Arena, Axis, ExprId, Node, ParamId};

const PRECEDENCE_ADD: u8 = 1;
const PRECEDENCE_MUL: u8 = 2;
const PRECEDENCE_NEG: u8 = 3;
const PRECEDENCE_POW: u8 = 4;
const PRECEDENCE_ATOM: u8 = 5;

/// Error returned when an expression cannot be written in formula syntax.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PrintError {
    /// An expression id does not refer to a node in the arena.
    UnknownExpr(ExprId),
    /// A `Const` node is NaN or infinite, which the parser rejects.
    NonFiniteConstant(ExprId),
    /// A `Const` node has a negative value or negative zero; the parser builds
    /// negation as a `Neg` node around a positive literal.
    NegativeConstant(ExprId),
    /// A `Param` node has no entry in the parameter-name table.
    MissingParameter(ParamId),
    /// A parameter name is empty, not an ASCII identifier, or is a reserved
    /// axis or function name.
    InvalidParameterName(ParamId),
    /// A parameter name occurs more than once in the table.
    DuplicateParameterName(ParamId),
    /// The node kind has no formula spelling (`Sign`).
    UnsupportedNode(ExprId),
    /// The expression graph is malformed: a node refers to itself or to a
    /// later node, violating the arena's child-before-parent invariant.
    MalformedGraph(ExprId),
}

impl fmt::Display for PrintError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownExpr(id) => write!(f, "expression id {} is not in the arena", id.index()),
            Self::NonFiniteConstant(id) => {
                write!(f, "constant at expression {} is not finite", id.index())
            }
            Self::NegativeConstant(id) => write!(
                f,
                "constant at expression {} is negative and has no formula literal",
                id.index()
            ),
            Self::MissingParameter(id) => {
                write!(f, "parameter {} has no name in the table", id.index())
            }
            Self::InvalidParameterName(id) => write!(
                f,
                "parameter {} has a name that is not a usable formula identifier",
                id.index()
            ),
            Self::DuplicateParameterName(id) => {
                write!(f, "parameter {} repeats a parameter name", id.index())
            }
            Self::UnsupportedNode(id) => write!(
                f,
                "expression {} uses a node that formula syntax cannot represent",
                id.index()
            ),
            Self::MalformedGraph(id) => write!(
                f,
                "expression {} refers to a child that is not earlier in the arena",
                id.index()
            ),
        }
    }
}

impl std::error::Error for PrintError {}

/// One pending output action of the iterative printer.
enum Task {
    /// Print a node with parentheses when its precedence is below the minimum.
    Node { id: ExprId, min_precedence: u8 },
    /// Append a fixed piece of syntax.
    Literal(&'static str),
    /// Append an owned piece of syntax (a constant, parameter or exponent).
    Owned(String),
}

/// Formats `root` as formula source that parses back to the same hash-consed
/// root when the parameter table matches the source.
///
/// `parameter_names[id.index()]` is the source name of [`ParamId`], normally
/// `ParsedExpression::parameters()`. Exact round trip requires the table to
/// contain only the parameters used by the expression, in first-use order and
/// without gaps; parsed parameter tables already have that form because the
/// printer emits operands left to right in source order. Names are checked
/// when printed (ASCII identifier, not a reserved axis or function name, and
/// unique in the table). Pass `&[]` for expressions without parameters.
pub fn print_expression(
    arena: &Arena,
    root: ExprId,
    parameter_names: &[String],
) -> Result<String, PrintError> {
    let mut output = String::new();
    let mut tasks = vec![Task::Node {
        id: root,
        min_precedence: PRECEDENCE_ADD,
    }];

    while let Some(task) = tasks.pop() {
        match task {
            Task::Literal(text) => output.push_str(text),
            Task::Owned(text) => output.push_str(&text),
            Task::Node { id, min_precedence } => {
                expand_node(
                    arena,
                    parameter_names,
                    id,
                    min_precedence,
                    &mut tasks,
                    &mut output,
                )?;
            }
        }
    }
    Ok(output)
}

/// Expands one node into direct atom output or pending child tasks.
fn expand_node(
    arena: &Arena,
    parameter_names: &[String],
    id: ExprId,
    min_precedence: u8,
    tasks: &mut Vec<Task>,
    output: &mut String,
) -> Result<(), PrintError> {
    let Some(node) = arena.node(id).copied() else {
        return Err(PrintError::UnknownExpr(id));
    };
    validate_children(arena, id, node)?;
    if precedence(node) < min_precedence {
        output.push('(');
        tasks.push(Task::Literal(")"));
    }

    match node {
        Node::Const(bits) => {
            let value = f64::from_bits(bits);
            if !value.is_finite() {
                return Err(PrintError::NonFiniteConstant(id));
            }
            if value.is_sign_negative() {
                return Err(PrintError::NegativeConstant(id));
            }
            output.push_str(&format_constant(value));
        }
        Node::Var(axis) => output.push_str(axis_name(axis)),
        Node::Param(param) => {
            let name = parameter_names
                .get(param.index())
                .ok_or(PrintError::MissingParameter(param))?;
            validate_parameter_name(name, param, parameter_names)?;
            output.push_str(name);
        }
        Node::Add(lhs, rhs) => expand_add(arena, lhs, rhs, tasks),
        Node::Mul(lhs, rhs) => {
            tasks.push(Task::Node {
                id: rhs,
                min_precedence: PRECEDENCE_NEG,
            });
            tasks.push(Task::Literal(" * "));
            tasks.push(Task::Node {
                id: lhs,
                min_precedence: PRECEDENCE_MUL,
            });
        }
        Node::Neg(inner) => {
            tasks.push(Task::Node {
                id: inner,
                min_precedence: PRECEDENCE_NEG,
            });
            tasks.push(Task::Literal("-"));
        }
        Node::Powi(base, exponent) => {
            tasks.push(Task::Owned(exponent_text(exponent)));
            tasks.push(Task::Literal("^"));
            tasks.push(Task::Node {
                id: base,
                min_precedence: PRECEDENCE_ATOM,
            });
        }
        Node::Sin(arg) => push_unary_call(tasks, "sin(", arg),
        Node::Cos(arg) => push_unary_call(tasks, "cos(", arg),
        Node::Exp(arg) => push_unary_call(tasks, "exp(", arg),
        Node::Abs(arg) => push_unary_call(tasks, "abs(", arg),
        Node::Min(lhs, rhs) => push_binary_call(tasks, "min(", lhs, rhs),
        Node::Max(lhs, rhs) => push_binary_call(tasks, "max(", lhs, rhs),
        Node::Sign(_) => return Err(PrintError::UnsupportedNode(id)),
    }
    Ok(())
}

/// Emits an addition, using the source `-` form when the right child is `Neg`.
fn expand_add(arena: &Arena, lhs: ExprId, rhs: ExprId, tasks: &mut Vec<Task>) {
    if let Some(Node::Neg(inner)) = arena.node(rhs).copied() {
        tasks.push(Task::Node {
            id: inner,
            min_precedence: PRECEDENCE_MUL,
        });
        tasks.push(Task::Literal(" - "));
    } else {
        tasks.push(Task::Node {
            id: rhs,
            min_precedence: PRECEDENCE_MUL,
        });
        tasks.push(Task::Literal(" + "));
    }
    tasks.push(Task::Node {
        id: lhs,
        min_precedence: PRECEDENCE_ADD,
    });
}

/// Pushes a one-argument function call, argument first on top of the stack.
fn push_unary_call(tasks: &mut Vec<Task>, prefix: &'static str, arg: ExprId) {
    tasks.push(Task::Literal(")"));
    tasks.push(Task::Node {
        id: arg,
        min_precedence: PRECEDENCE_ADD,
    });
    tasks.push(Task::Literal(prefix));
}

/// Pushes a two-argument function call, left argument first on the stack.
fn push_binary_call(tasks: &mut Vec<Task>, prefix: &'static str, lhs: ExprId, rhs: ExprId) {
    tasks.push(Task::Literal(")"));
    tasks.push(Task::Node {
        id: rhs,
        min_precedence: PRECEDENCE_ADD,
    });
    tasks.push(Task::Literal(", "));
    tasks.push(Task::Node {
        id: lhs,
        min_precedence: PRECEDENCE_ADD,
    });
    tasks.push(Task::Literal(prefix));
}

/// Returns the output precedence of a node.
fn precedence(node: Node) -> u8 {
    match node {
        Node::Add(..) => PRECEDENCE_ADD,
        Node::Mul(..) => PRECEDENCE_MUL,
        Node::Neg(..) => PRECEDENCE_NEG,
        Node::Powi(..) => PRECEDENCE_POW,
        Node::Const(..)
        | Node::Var(..)
        | Node::Param(..)
        | Node::Sin(..)
        | Node::Cos(..)
        | Node::Exp(..)
        | Node::Abs(..)
        | Node::Min(..)
        | Node::Max(..)
        | Node::Sign(..) => PRECEDENCE_ATOM,
    }
}

/// Rejects children that are missing or not earlier than their parent.
///
/// Valid arenas always store children before parents, so this check bounds
/// every walk and turns a malformed or cross-arena graph into an error instead
/// of an unbounded loop.
fn validate_children(arena: &Arena, id: ExprId, node: Node) -> Result<(), PrintError> {
    match node {
        Node::Add(lhs, rhs) | Node::Mul(lhs, rhs) | Node::Min(lhs, rhs) | Node::Max(lhs, rhs) => {
            validate_child(arena, id, lhs)?;
            validate_child(arena, id, rhs)
        }
        Node::Neg(inner)
        | Node::Powi(inner, _)
        | Node::Sin(inner)
        | Node::Cos(inner)
        | Node::Exp(inner)
        | Node::Abs(inner)
        | Node::Sign(inner) => validate_child(arena, id, inner),
        Node::Const(_) | Node::Var(_) | Node::Param(_) => Ok(()),
    }
}

/// Checks one child of `parent` is present and earlier in the arena.
fn validate_child(arena: &Arena, parent: ExprId, child: ExprId) -> Result<(), PrintError> {
    if arena.node(child).is_none() {
        return Err(PrintError::UnknownExpr(child));
    }
    if child.index() >= parent.index() {
        return Err(PrintError::MalformedGraph(parent));
    }
    Ok(())
}

/// Returns the formula spelling of an axis.
const fn axis_name(axis: Axis) -> &'static str {
    match axis {
        Axis::X => "x",
        Axis::Y => "y",
        Axis::Z => "z",
    }
}

/// Formats a finite non-negative constant so parsing it recreates the same bits.
fn format_constant(value: f64) -> String {
    if value.fract() == 0.0 && value.abs() < 1e16 {
        format!("{value:.0}")
    } else {
        format!("{value:?}")
    }
}

/// Formats a power exponent, including `i32::MIN` via the grammar's nested power.
fn exponent_text(exponent: i32) -> String {
    if exponent == i32::MIN {
        String::from("(-2)^31")
    } else {
        exponent.to_string()
    }
}

/// Returns an error unless `name` can be printed as a named parameter.
fn validate_parameter_name(
    name: &str,
    param: ParamId,
    parameter_names: &[String],
) -> Result<(), PrintError> {
    let mut chars = name.chars();
    let valid_start =
        matches!(chars.next(), Some(first) if first.is_ascii_alphabetic() || first == '_');
    let valid_rest = chars.all(|ch| ch.is_ascii_alphanumeric() || ch == '_');
    let reserved = matches!(
        name,
        "x" | "y" | "z" | "sin" | "cos" | "exp" | "abs" | "min" | "max"
    );
    if !valid_start || !valid_rest || reserved {
        return Err(PrintError::InvalidParameterName(param));
    }
    if parameter_names
        .iter()
        .filter(|other| other.as_str() == name)
        .count()
        > 1
    {
        return Err(PrintError::DuplicateParameterName(param));
    }
    Ok(())
}
