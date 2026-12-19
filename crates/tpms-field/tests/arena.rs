// SPDX-License-Identifier: Apache-2.0

//! P1-01: arena interning, node storage and hash-consing tests.

use tpms_field::{Arena, Axis, ExprId, Node, ParamId};

fn build_gyroid(arena: &mut Arena) -> ExprId {
    let x = arena.var(Axis::X);
    let y = arena.var(Axis::Y);
    let z = arena.var(Axis::Z);
    let sin_x = arena.sin(x);
    let cos_y = arena.cos(y);
    let term_x = arena.mul(sin_x, cos_y);
    let sin_y = arena.sin(y);
    let cos_z = arena.cos(z);
    let term_y = arena.mul(sin_y, cos_z);
    let sin_z = arena.sin(z);
    let cos_x = arena.cos(x);
    let term_z = arena.mul(sin_z, cos_x);
    let sum_xy = arena.add(term_x, term_y);
    arena.add(sum_xy, term_z)
}

#[test]
fn building_the_same_expression_twice_returns_the_same_id() {
    let mut arena = Arena::new();
    let first = build_gyroid(&mut arena);
    assert_eq!(arena.len(), 14, "gyroid should intern to 14 distinct nodes");

    let second = build_gyroid(&mut arena);
    assert_eq!(first, second);
    assert_eq!(arena.len(), 14, "rebuilding must not add nodes");

    let x = arena.var(Axis::X);
    assert_eq!(x, arena.var(Axis::X));
    let sin_x = arena.sin(x);
    assert_eq!(sin_x, arena.sin(x));
    let x_again = arena.var(Axis::X);
    let sin_again = arena.sin(x_again);
    assert_eq!(sin_again, sin_x);
}

#[test]
fn shared_subexpressions_are_interned_once_even_when_built_again() {
    let mut arena = Arena::new();
    let x = arena.var(Axis::X);
    let y = arena.var(Axis::Y);
    let sin_x = arena.sin(x);
    let neg_y = arena.neg(y);
    let _unrelated = arena.exp(neg_y);
    let x_again = arena.var(Axis::X);
    let sin_x_again = arena.sin(x_again);
    assert_eq!(sin_x, sin_x_again);
    let cos_y = arena.cos(y);
    let sum = arena.add(sin_x, cos_y);
    let y_again = arena.var(Axis::Y);
    let cos_y_again = arena.cos(y_again);
    let sum_again = arena.add(sin_x_again, cos_y_again);
    assert_eq!(sum, sum_again);
}

#[test]
fn distinct_nodes_get_distinct_ids() {
    let mut arena = Arena::new();
    let one = arena.constant(1.0);
    let two = arena.constant(2.0);
    let x = arena.var(Axis::X);
    let y = arena.var(Axis::Y);
    let z = arena.var(Axis::Z);
    let ids = [one, two, x, y, z];
    for (index, left) in ids.iter().enumerate() {
        for right in &ids[index + 1..] {
            assert_ne!(left, right);
        }
    }
    let neg_x = arena.neg(x);
    assert_ne!(neg_x, x);
    let neg_neg_x = arena.neg(neg_x);
    assert_ne!(neg_neg_x, x, "structural, not simplified");
    assert_ne!(arena.add(x, y), arena.add(y, x), "not canonicalised");
    assert_ne!(arena.mul(x, y), arena.mul(y, x));
    assert_ne!(arena.powi(x, 2), arena.powi(x, 3));
    assert_ne!(arena.min(x, y), arena.max(x, y));
    assert_ne!(arena.exp(x), arena.abs(x));
    assert_ne!(arena.sign(x), arena.abs(x));
}

#[test]
fn constants_are_interned_by_bit_pattern() {
    let mut arena = Arena::new();
    let pos_zero = arena.constant(0.0);
    let neg_zero = arena.constant(-0.0);
    assert_ne!(pos_zero, neg_zero);
    assert_eq!(pos_zero, arena.constant(0.0));
    assert_eq!(neg_zero, arena.constant(-0.0));
    assert_eq!(arena.node(pos_zero), Some(&Node::Const(0_u64)));

    let quiet_nan = arena.constant(f64::NAN);
    let other_nan = arena.constant(f64::from_bits(0x7ff8_0000_0000_0001));
    assert_ne!(quiet_nan, other_nan);
    assert_eq!(quiet_nan, arena.constant(f64::NAN));
    assert_eq!(
        arena.node(other_nan),
        Some(&Node::Const(0x7ff8_0000_0000_0001))
    );
}

#[test]
fn nodes_keep_children_before_parents_in_topological_order() {
    let mut arena = Arena::new();
    assert!(arena.is_empty());
    let x = arena.var(Axis::X);
    let y = arena.var(Axis::Y);
    let sum = arena.add(x, y);
    assert_eq!(arena.len(), 3);
    assert_eq!(arena.node(x), Some(&Node::Var(Axis::X)));
    assert_eq!(arena.node(y), Some(&Node::Var(Axis::Y)));
    assert_eq!(arena.node(sum), Some(&Node::Add(x, y)));
    assert_eq!(sum.index(), 2);
    assert_eq!(
        arena.nodes(),
        &[Node::Var(Axis::X), Node::Var(Axis::Y), Node::Add(x, y)]
    );
    for (index, node) in arena.nodes().iter().enumerate() {
        match *node {
            Node::Add(lhs, rhs) => {
                assert!(lhs.index() < index);
                assert!(rhs.index() < index);
            }
            Node::Var(_) | Node::Const(_) | Node::Param(_) => {}
            other => panic!("unexpected node in simple arena: {other:?}"),
        }
    }
}

#[test]
fn all_constructors_store_the_expected_node() {
    let mut arena = Arena::new();
    let x = arena.var(Axis::X);
    let k = arena.constant(2.5);
    let param = arena.param(ParamId::new(3));
    let cases = [
        (arena.add(x, k), Node::Add(x, k)),
        (arena.mul(x, k), Node::Mul(x, k)),
        (arena.neg(x), Node::Neg(x)),
        (arena.powi(x, -2), Node::Powi(x, -2)),
        (arena.sin(x), Node::Sin(x)),
        (arena.cos(x), Node::Cos(x)),
        (arena.exp(x), Node::Exp(x)),
        (arena.abs(x), Node::Abs(x)),
        (arena.sign(x), Node::Sign(x)),
        (arena.min(x, k), Node::Min(x, k)),
        (arena.max(x, k), Node::Max(x, k)),
    ];
    for (id, expected) in cases {
        assert_eq!(arena.node(id), Some(&expected));
    }
    assert_eq!(arena.node(param), Some(&Node::Param(ParamId::new(3))));
}

#[test]
fn parameter_ids_are_interned_by_value_and_expose_their_index() {
    let mut arena = Arena::new();
    let p0 = ParamId::new(0);
    let p1 = ParamId::new(1);
    assert_eq!(p0.index(), 0);
    assert_eq!(p1.index(), 1);
    let first = arena.param(p0);
    assert_eq!(first, arena.param(p0));
    assert_ne!(first, arena.param(p1));
    assert_eq!(arena.len(), 2);
}

#[test]
fn node_lookup_returns_none_for_ids_outside_the_arena() {
    let mut source = Arena::new();
    let id = source.var(Axis::Z);
    let target = Arena::new();
    assert_eq!(target.node(id), None);
    assert_eq!(source.node(id), Some(&Node::Var(Axis::Z)));
}
