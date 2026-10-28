//! Box geometry the layout tools share (web pages, native windows): which siblings sit side by side or
//! stacked and how far their edges are apart, how far a box sticks out of its parent, and how much two
//! boxes overlap.
//!
//! Ports `backend/src/agent-tools/layout/geometry.ts`. Boxes are x, y, width, height in whatever unit
//! the caller measures in. The callers decide what counts as a slip and word the findings themselves.

use std::collections::HashMap;

pub type Box4 = [f64; 4];

/// A node as the geometry sees it: the node it is inside (-1 for the top) and its box.
#[derive(Debug, Clone, Copy)]
pub struct Boxed {
    pub parent: isize,
    pub box4: Box4,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Axis {
    /// Side by side, so tops and bottoms line up.
    Row,
    /// Stacked, so lefts and rights do.
    Column,
}

/// Two siblings that line up along one axis, and how far b's edges are from a's along it: positive
/// means b's edge is further down (row) or right (column), or b is bigger. `a` and `b` index the nodes
/// handed to [`sibling_pairs`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SiblingPair {
    pub a: usize,
    pub b: usize,
    pub axis: Axis,
    pub start: f64,
    pub center: f64,
    pub end: f64,
    pub size: f64,
}

/// Every pair of siblings side by side or stacked, a before b in the nodes' order, parents in the order
/// they first appear. `include` leaves nodes out.
pub fn sibling_pairs(nodes: &[Boxed], include: &dyn Fn(usize) -> bool) -> Vec<SiblingPair> {
    let mut order: Vec<isize> = Vec::new();
    let mut by_parent: HashMap<isize, Vec<usize>> = HashMap::new();
    for (index, node) in nodes.iter().enumerate() {
        if !include(index) {
            continue;
        }
        if !by_parent.contains_key(&node.parent) {
            order.push(node.parent);
        }
        by_parent.entry(node.parent).or_default().push(index);
    }
    let mut pairs = Vec::new();
    for parent in order {
        let siblings = &by_parent[&parent];
        for i in 0..siblings.len() {
            for j in i + 1..siblings.len() {
                let (a, b) = (siblings[i], siblings[j]);
                let [ax, ay, aw, ah] = nodes[a].box4;
                let [bx, by, bw, bh] = nodes[b].box4;
                let row_overlap = (ay + ah).min(by + bh) - ay.max(by);
                let col_overlap = (ax + aw).min(bx + bw) - ax.max(bx);
                if row_overlap >= ah.min(bh) / 2.0 && col_overlap <= 0.0 {
                    pairs.push(SiblingPair {
                        a,
                        b,
                        axis: Axis::Row,
                        start: by - ay,
                        center: by + bh / 2.0 - (ay + ah / 2.0),
                        end: by + bh - (ay + ah),
                        size: bh - ah,
                    });
                } else if col_overlap >= aw.min(bw) / 2.0 && row_overlap <= 0.0 {
                    pairs.push(SiblingPair {
                        a,
                        b,
                        axis: Axis::Column,
                        start: bx - ax,
                        center: bx + bw / 2.0 - (ax + aw / 2.0),
                        end: bx + bw - (ax + aw),
                        size: bw - aw,
                    });
                }
            }
        }
    }
    pairs
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Left,
    Top,
    Right,
    Bottom,
}

impl Side {
    pub fn name(self) -> &'static str {
        match self {
            Side::Left => "left",
            Side::Top => "top",
            Side::Right => "right",
            Side::Bottom => "bottom",
        }
    }
}

/// How far a box reaches past each side of its parent's box (negative = inside).
pub fn outside_by(b: Box4, parent: Box4) -> [(Side, f64); 4] {
    let [x, y, w, h] = b;
    let [px, py, pw, ph] = parent;
    [
        (Side::Left, px - x),
        (Side::Top, py - y),
        (Side::Right, x + w - (px + pw)),
        (Side::Bottom, y + h - (py + ph)),
    ]
}

/// The width and height two boxes share (zero or negative when they do not overlap).
pub fn overlap_size(a: Box4, b: Box4) -> (f64, f64) {
    (
        (a[0] + a[2]).min(b[0] + b[2]) - a[0].max(b[0]),
        (a[1] + a[3]).min(b[1] + b[3]) - a[1].max(b[1]),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(parent: isize, b: Box4) -> Boxed {
        Boxed { parent, box4: b }
    }

    #[test]
    fn pairs_siblings_side_by_side_or_stacked_with_their_edge_offsets() {
        let nodes = [
            node(-1, [0.0, 0.0, 500.0, 500.0]),
            node(0, [10.0, 10.0, 80.0, 30.0]),
            node(0, [100.0, 14.0, 80.0, 30.0]),
            node(0, [10.0, 60.0, 80.0, 30.0]),
        ];
        let pairs = sibling_pairs(&nodes, &|_| true);
        let shown: Vec<_> = pairs
            .iter()
            .map(|p| (p.axis, p.start, p.center, p.end, p.size))
            .collect();
        assert_eq!(
            shown,
            [
                (Axis::Row, 4.0, 4.0, 4.0, 0.0),
                (Axis::Column, 0.0, 0.0, 0.0, 0.0)
            ]
        );
        assert_eq!((pairs[0].a, pairs[0].b), (1, 2));
        assert_eq!((pairs[1].a, pairs[1].b), (1, 3));
    }

    #[test]
    fn leaves_out_what_include_refuses() {
        let nodes = [
            node(-1, [0.0, 0.0, 80.0, 30.0]),
            node(-1, [100.0, 4.0, 80.0, 30.0]),
        ];
        assert_eq!(sibling_pairs(&nodes, &|i| i == 0).len(), 0);
        assert_eq!(sibling_pairs(&nodes, &|_| true).len(), 1);
    }

    #[test]
    fn measures_how_far_a_box_sticks_out_and_how_much_two_overlap() {
        let past: Vec<_> = outside_by([90.0, 10.0, 20.0, 20.0], [0.0, 0.0, 100.0, 100.0])
            .into_iter()
            .filter(|(_, d)| *d > 0.0)
            .collect();
        assert_eq!(past, [(Side::Right, 10.0)]);
        assert_eq!(
            overlap_size([0.0, 0.0, 50.0, 50.0], [40.0, 30.0, 50.0, 50.0]),
            (10.0, 20.0)
        );
    }
}
