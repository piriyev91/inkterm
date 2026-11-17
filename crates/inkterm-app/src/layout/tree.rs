//! Split tree of one tab (FR-SPL-1): an n-ary tree whose splits carry ratios.
//!
//! Invariants kept by every operation (checked by [`SplitTree::check`]):
//! - a split has at least two children and one ratio per child;
//! - ratios are finite, positive and sum to 1;
//! - a split's child split never has the same axis as its parent (flattened), so three panes
//!   split right in a row are one split with three children and equalise gives thirds.

use super::geom::{Axis, Direction, PxRect};

/// Identifier of a pane, unique across all windows of the process.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PaneId(pub u64);

/// A node of the split tree.
#[derive(Debug, Clone, PartialEq)]
pub enum Node {
    Leaf(PaneId),
    Split(Split),
}

/// An inner node: children laid out along `axis` with relative sizes `ratios`.
#[derive(Debug, Clone, PartialEq)]
pub struct Split {
    axis: Axis,
    children: Vec<Node>,
    ratios: Vec<f64>,
}

impl Split {
    /// A split from parts; `None` unless there is one ratio per child (ratios are normalised;
    /// invalid ones become equal shares).
    pub fn new(axis: Axis, children: Vec<Node>, ratios: Vec<f64>) -> Option<Self> {
        if children.is_empty() || children.len() != ratios.len() {
            return None;
        }
        let mut s = Self {
            axis,
            children,
            ratios,
        };
        normalise(&mut s.ratios);
        Some(s)
    }

    pub fn axis(&self) -> Axis {
        self.axis
    }

    pub fn children(&self) -> &[Node] {
        &self.children
    }

    pub fn ratios(&self) -> &[f64] {
        &self.ratios
    }
}

/// Identifies one divider: the split at `path` (child indices from the root) and the gap
/// between its children `index` and `index + 1`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct DividerId {
    pub path: Vec<usize>,
    pub index: usize,
}

/// A divider laid out in device pixels.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Divider {
    pub id: DividerId,
    /// Axis of the split; `Axis::X` is a vertical bar between side-by-side panes.
    pub axis: Axis,
    /// The visible desk gap (6 pt).
    pub rect: PxRect,
    /// The draggable hit area (10 pt, centred on `rect`).
    pub hit: PxRect,
    /// Start of child `index` and end of child `index + 1` along `axis`.
    pub span: (i32, i32),
}

/// The split tree of one tab.
#[derive(Debug, Clone, PartialEq)]
pub struct SplitTree {
    root: Node,
}

/// Rescale ratios to sum 1; any invalid ratio (non-finite, <= 0) resets all to equal shares.
fn normalise(ratios: &mut [f64]) {
    let n = ratios.len();
    if n == 0 {
        return;
    }
    let sum: f64 = ratios.iter().sum();
    if ratios.iter().any(|r| !r.is_finite() || *r <= 0.0) || !sum.is_finite() || sum <= 0.0 {
        ratios.fill(1.0 / n as f64);
    } else if (sum - 1.0).abs() > 1e-12 {
        // Leave already-normalised ratios bit-identical so a session round trip lays out
        // to exactly the same pixels.
        for r in ratios.iter_mut() {
            *r /= sum;
        }
    }
}

/// Collapse one-child splits and flatten same-axis nesting, bottom-up.
fn normalise_node(node: Node) -> Node {
    let Node::Split(split) = node else {
        return node;
    };
    let axis = split.axis;
    let mut children = Vec::with_capacity(split.children.len());
    let mut ratios = Vec::with_capacity(split.children.len());
    let mut base = split.ratios;
    normalise(&mut base);
    for (child, r) in split.children.into_iter().zip(base) {
        match normalise_node(child) {
            Node::Split(inner) if inner.axis == axis => {
                for (c, ir) in inner.children.into_iter().zip(inner.ratios) {
                    children.push(c);
                    ratios.push(r * ir);
                }
            }
            other => {
                children.push(other);
                ratios.push(r);
            }
        }
    }
    if children.len() == 1 {
        return children.pop().unwrap_or(Node::Leaf(PaneId(0)));
    }
    normalise(&mut ratios);
    Node::Split(Split {
        axis,
        children,
        ratios,
    })
}

fn collect_panes(node: &Node, out: &mut Vec<PaneId>) {
    match node {
        Node::Leaf(p) => out.push(*p),
        Node::Split(s) => s.children.iter().for_each(|c| collect_panes(c, out)),
    }
}

fn find_path(node: &Node, pane: PaneId, path: &mut Vec<usize>) -> bool {
    match node {
        Node::Leaf(p) => *p == pane,
        Node::Split(s) => {
            for (i, c) in s.children.iter().enumerate() {
                path.push(i);
                if find_path(c, pane, path) {
                    return true;
                }
                path.pop();
            }
            false
        }
    }
}

/// Smallest length of `node` along `axis` that keeps every pane at `min` (px).
fn min_extent(node: &Node, axis: Axis, min: (i32, i32), div: i32) -> i32 {
    match node {
        Node::Leaf(_) => match axis {
            Axis::X => min.0,
            Axis::Y => min.1,
        },
        Node::Split(s) => {
            let it = s.children.iter().map(|c| min_extent(c, axis, min, div));
            if s.axis == axis {
                let gaps = i32::try_from(s.children.len().saturating_sub(1)).unwrap_or(0) * div;
                it.sum::<i32>() + gaps
            } else {
                it.max().unwrap_or(0)
            }
        }
    }
}

impl SplitTree {
    /// A tree with one pane.
    pub fn new(pane: PaneId) -> Self {
        Self {
            root: Node::Leaf(pane),
        }
    }

    /// A tree from an arbitrary node (session restore): one-child splits collapse, same-axis
    /// nesting flattens, ratios normalise. `None` when a pane id repeats.
    pub fn from_root(root: Node) -> Option<Self> {
        let tree = Self {
            root: normalise_node(root),
        };
        let mut panes = tree.panes();
        let n = panes.len();
        panes.sort_unstable();
        panes.dedup();
        (panes.len() == n).then_some(tree)
    }

    pub fn root(&self) -> &Node {
        &self.root
    }

    /// Panes in tree order (depth first, left/top first): the next/previous pane order.
    pub fn panes(&self) -> Vec<PaneId> {
        let mut out = Vec::new();
        collect_panes(&self.root, &mut out);
        out
    }

    pub fn contains(&self, pane: PaneId) -> bool {
        self.path_of(pane).is_some()
    }

    fn path_of(&self, pane: PaneId) -> Option<Vec<usize>> {
        let mut path = Vec::new();
        find_path(&self.root, pane, &mut path).then_some(path)
    }

    fn node_mut(&mut self, path: &[usize]) -> Option<&mut Node> {
        let mut node = &mut self.root;
        for &i in path {
            match node {
                Node::Split(s) => node = s.children.get_mut(i)?,
                Node::Leaf(_) => return None,
            }
        }
        Some(node)
    }

    fn node(&self, path: &[usize]) -> Option<&Node> {
        let mut node = &self.root;
        for &i in path {
            match node {
                Node::Split(s) => node = s.children.get(i)?,
                Node::Leaf(_) => return None,
            }
        }
        Some(node)
    }

    fn split_mut(&mut self, path: &[usize]) -> Option<&mut Split> {
        match self.node_mut(path)? {
            Node::Split(s) => Some(s),
            Node::Leaf(_) => None,
        }
    }

    /// Split `target` and put `new` on side `dir` of it. Inside a split of the same axis the
    /// new pane becomes a sibling and the two share the target's ratio; otherwise the target
    /// is replaced by a two-pane split at 50%. False when `target` is absent or `new` exists.
    pub fn split(&mut self, target: PaneId, new: PaneId, dir: Direction) -> bool {
        if self.contains(new) {
            return false;
        }
        let Some(path) = self.path_of(target) else {
            return false;
        };
        let axis = dir.axis();
        let after = dir.is_forward();
        if let Some((&last, parent_path)) = path.split_last()
            && let Some(parent) = self.split_mut(parent_path)
            && parent.axis == axis
        {
            let half = parent.ratios[last] / 2.0;
            parent.ratios[last] = half;
            let idx = if after { last + 1 } else { last };
            parent.children.insert(idx, Node::Leaf(new));
            parent.ratios.insert(idx, half);
            normalise(&mut parent.ratios);
            return true;
        }
        let Some(node) = self.node_mut(&path) else {
            return false;
        };
        let children = if after {
            vec![Node::Leaf(target), Node::Leaf(new)]
        } else {
            vec![Node::Leaf(new), Node::Leaf(target)]
        };
        *node = Node::Split(Split {
            axis,
            children,
            ratios: vec![0.5, 0.5],
        });
        true
    }

    /// Remove `pane`; its previous sibling (or the next one when it was first) takes its
    /// space. False when the pane is absent or is the last pane (the tab closes instead).
    pub fn remove(&mut self, pane: PaneId) -> bool {
        let Some(path) = self.path_of(pane) else {
            return false;
        };
        let Some((&last, parent_path)) = path.split_last() else {
            return false;
        };
        let Some(parent) = self.split_mut(parent_path) else {
            return false;
        };
        let r = parent.ratios.remove(last);
        parent.children.remove(last);
        let heir = last.saturating_sub(1);
        parent.ratios[heir] += r;
        normalise(&mut parent.ratios);
        if parent.children.len() == 1 {
            let only = parent.children.pop().unwrap_or(Node::Leaf(pane));
            self.replace_flattened(parent_path, only);
        }
        true
    }

    /// Put `node` at `path`; a split with the grandparent's axis is spliced into it.
    fn replace_flattened(&mut self, path: &[usize], node: Node) {
        if let Some((&slot, gp_path)) = path.split_last()
            && let Node::Split(inner) = &node
            && let Some(gp) = self.split_mut(gp_path)
            && gp.axis == inner.axis
        {
            let Node::Split(inner) = node else { return };
            let r = gp.ratios.remove(slot);
            gp.children.remove(slot);
            for (k, (c, ir)) in inner.children.into_iter().zip(inner.ratios).enumerate() {
                gp.children.insert(slot + k, c);
                gp.ratios.insert(slot + k, r * ir);
            }
            normalise(&mut gp.ratios);
            return;
        }
        if let Some(slot) = self.node_mut(path) {
            *slot = node;
        }
    }

    /// Equal shares in every split (FR-SPL-1 "equalise").
    pub fn equalise(&mut self) {
        fn walk(node: &mut Node) {
            if let Node::Split(s) = node {
                let n = s.ratios.len() as f64;
                s.ratios.fill(1.0 / n);
                s.children.iter_mut().for_each(walk);
            }
        }
        walk(&mut self.root);
    }

    /// Lay the tree out in `area` with dividers `div` px wide; hit areas are `hit` px wide.
    pub fn layout(
        &self,
        area: PxRect,
        div: i32,
        hit: i32,
    ) -> (Vec<(PaneId, PxRect)>, Vec<Divider>) {
        let mut panes = Vec::new();
        let mut dividers = Vec::new();
        let mut path = Vec::new();
        layout_node(
            &self.root,
            area,
            div,
            hit,
            &mut path,
            &mut panes,
            &mut dividers,
        );
        (panes, dividers)
    }

    /// The divider to move for a keyboard resize of `pane` toward `dir`: in the deepest
    /// ancestor split along that axis, the divider on the `dir` side of the pane, else the
    /// one on the other side.
    pub fn divider_for_resize(&self, pane: PaneId, dir: Direction) -> Option<DividerId> {
        let path = self.path_of(pane)?;
        let axis = dir.axis();
        for depth in (0..path.len()).rev() {
            let parent_path = &path[..depth];
            let k = path[depth];
            let Some(Node::Split(s)) = self.node(parent_path) else {
                continue;
            };
            if s.axis != axis {
                continue;
            }
            let n = s.children.len();
            let after = (k + 1 < n).then_some(k);
            let before = k.checked_sub(1);
            let index = if dir.is_forward() {
                after.or(before)
            } else {
                before.or(after)
            };
            if let Some(index) = index {
                return Some(DividerId {
                    path: parent_path.to_vec(),
                    index,
                });
            }
        }
        None
    }

    /// Move a divider so that child `index` becomes `first` px long, clamped so both
    /// neighbouring subtrees keep every pane at `min` (px). `div` is the divider width and
    /// `span` the laid-out span of the two children (from [`Divider::span`]). True when the
    /// ratios changed.
    pub fn move_divider(
        &mut self,
        id: &DividerId,
        first: i32,
        span: (i32, i32),
        div: i32,
        min: (i32, i32),
    ) -> bool {
        let Some(s) = self.split_mut(&id.path) else {
            return false;
        };
        let i = id.index;
        if i + 1 >= s.children.len() {
            return false;
        }
        let pair = span.1 - span.0 - div;
        if pair <= 0 {
            return false;
        }
        let lo = min_extent(&s.children[i], s.axis, min, div);
        let hi = pair - min_extent(&s.children[i + 1], s.axis, min, div);
        if lo > hi {
            return false;
        }
        let first = first.clamp(lo, hi);
        let sum = s.ratios[i] + s.ratios[i + 1];
        let a = sum * f64::from(first) / f64::from(pair);
        let b = sum - a;
        if a <= 0.0 || b <= 0.0 || (a - s.ratios[i]).abs() < 1e-12 {
            return false;
        }
        s.ratios[i] = a;
        s.ratios[i + 1] = b;
        normalise(&mut s.ratios);
        true
    }

    /// Check the invariants (tests and debug assertions).
    pub fn check(&self) -> Result<(), String> {
        fn walk(node: &Node, parent: Option<Axis>) -> Result<(), String> {
            let Node::Split(s) = node else { return Ok(()) };
            if s.children.len() < 2 {
                return Err(format!("split with {} children", s.children.len()));
            }
            if s.children.len() != s.ratios.len() {
                return Err("ratio count differs from child count".into());
            }
            if Some(s.axis) == parent {
                return Err("split nested in a split of the same axis".into());
            }
            if s.ratios.iter().any(|r| !r.is_finite() || *r <= 0.0) {
                return Err(format!("invalid ratio in {:?}", s.ratios));
            }
            let sum: f64 = s.ratios.iter().sum();
            if (sum - 1.0).abs() > 1e-9 {
                return Err(format!("ratios sum to {sum}"));
            }
            s.children.iter().try_for_each(|c| walk(c, Some(s.axis)))
        }
        walk(&self.root, None)?;
        let mut panes = self.panes();
        let n = panes.len();
        panes.sort_unstable();
        panes.dedup();
        if panes.len() != n {
            return Err("duplicate pane id".into());
        }
        Ok(())
    }
}

#[allow(clippy::too_many_arguments)]
fn layout_node(
    node: &Node,
    rect: PxRect,
    div: i32,
    hit: i32,
    path: &mut Vec<usize>,
    panes: &mut Vec<(PaneId, PxRect)>,
    dividers: &mut Vec<Divider>,
) {
    let s = match node {
        Node::Leaf(p) => {
            panes.push((*p, rect));
            return;
        }
        Node::Split(s) => s,
    };
    let axis = s.axis;
    let n = s.children.len();
    let gaps = i32::try_from(n.saturating_sub(1)).unwrap_or(i32::MAX);
    let total = rect.len(axis).max(0);
    // Too small for the dividers: drop them rather than leave the area.
    let div = if gaps > 0 && total >= div.saturating_mul(gaps) {
        div
    } else {
        0
    };
    let avail = total - div * gaps;
    let start = rect.start(axis);
    let mut pos = start;
    let mut prev_edge = 0;
    let mut cum = 0.0;
    let mut child_starts = Vec::with_capacity(n);
    let mut mine = Vec::with_capacity(n.saturating_sub(1));
    for (i, (child, r)) in s.children.iter().zip(&s.ratios).enumerate() {
        cum += r;
        let edge = if i + 1 == n {
            avail
        } else {
            ((f64::from(avail) * cum).round() as i32).clamp(prev_edge, avail)
        };
        let size = edge - prev_edge;
        child_starts.push(pos);
        path.push(i);
        layout_node(
            child,
            rect.with_span(axis, pos, size),
            div,
            hit,
            path,
            panes,
            dividers,
        );
        path.pop();
        pos += size;
        prev_edge = edge;
        if i + 1 < n {
            let bar = rect.with_span(axis, pos, div);
            let grow = (hit - div).max(0);
            let hit_rect = rect.with_span(axis, pos - grow / 2, div + grow);
            mine.push(dividers.len());
            dividers.push(Divider {
                id: DividerId {
                    path: path.clone(),
                    index: i,
                },
                axis,
                rect: bar,
                hit: hit_rect,
                span: (child_starts[i], 0),
            });
            pos += div;
        }
    }
    // Fill in the end of child `index + 1` for the dividers of this split.
    for (i, &d) in mine.iter().enumerate() {
        dividers[d].span.1 = if i + 2 < n {
            child_starts[i + 2] - div
        } else {
            start + total
        };
    }
}
