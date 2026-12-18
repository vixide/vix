//! Pruning the undo tree to its `max_items` cap: off-path leaves first,
//! then the oldest state after the root once the tree is a single path (see
//! [`crate::history`] and the spec's "History cap").

use super::History;

impl History {
    /// Drop the oldest off-path leaf states (or, when strictly linear, the
    /// oldest state right after the root) until the live count is within
    /// `max_items` (a no-op when `max_items` is 0 or already within bounds).
    pub(super) fn prune(&mut self) {
        if self.max_items == 0 {
            return;
        }
        if self.live_count == 0 {
            self.live_count = self.nodes.iter().filter(|n| n.is_some()).count();
        }
        while self.live_count > self.max_items {
            // Fast path: when no branches exist, drop the single oldest child
            // of the root (`0 -> oldest -> next` becomes `0 -> next`) in O(1)
            // without scanning the arena.
            if self.has_branches == Some(false) {
                if !self.prune_linear_stem() {
                    return;
                }
                continue;
            }
            self.raise_prune_floor();
            // Lowest index == oldest. Only leaves go, so no node is ever
            // orphaned and the tree stays connected. The root-to-current path
            // is never pruned (undo would lose its way back), and the only
            // leaf on it is the current state itself: every other state on
            // it has the next one as a child. So a leaf is pruned unless it
            // is current, with no walk of the path per edit (T999: that walk
            // made each edit after an undo cost O(history) once full).
            let current = self.current;
            let victim = self
                .nodes
                .iter()
                .enumerate()
                .skip(self.prune_floor)
                .find_map(|(i, n)| {
                    n.as_ref()
                        .filter(|nd| nd.children.is_empty() && i != current)
                        .map(|_| i)
                });
            let Some(v) = victim else {
                // Every remaining live node is on the root-to-current path:
                // the history is now strictly linear, so trim the oldest stem
                // after the root instead of growing without bound.
                self.has_branches = Some(false);
                if !self.prune_linear_stem() {
                    return;
                }
                continue;
            };
            if let Some(parent) = self.node(v).and_then(|n| n.parent)
                && let Some(p) = self.node_mut(parent)
            {
                p.children.retain(|&c| c != v);
                // Keep `active_child` pointing at a live node.
                if p.active_child == Some(v) {
                    p.active_child = p.children.last().copied();
                }
            }
            #[expect(
                clippy::indexing_slicing,
                reason = "v was yielded by self.nodes.iter().enumerate()"
            )]
            {
                self.nodes[v] = None;
            }
            self.live_count = self.live_count.saturating_sub(1);
        }
    }

    /// Move [`Self::prune_floor`] past the tombstones just above it.
    fn raise_prune_floor(&mut self) {
        let mut floor = self.prune_floor.max(1);
        while self.nodes.get(floor).is_some_and(Option::is_none) {
            floor = floor.saturating_add(1);
        }
        self.prune_floor = floor;
    }

    /// Rebase a strictly linear root stem `0 -> oldest -> next` to `0 -> next`,
    /// freeing `oldest` in O(1). The root now stands for the state `oldest`
    /// produced, so it takes over `oldest`'s timestamp. Returns `false` if
    /// the root has no prunable linear child (e.g. `max_items < 2` or
    /// `oldest == current`).
    pub(super) fn prune_linear_stem(&mut self) -> bool {
        let Some(oldest) = self
            .node(0)
            .filter(|root| root.children.len() == 1)
            .and_then(|root| root.children.first().copied())
        else {
            return false;
        };
        if oldest == self.current {
            return false;
        }
        let Some((next, oldest_at)) = self
            .node(oldest)
            .filter(|nd| nd.children.len() == 1)
            .and_then(|nd| nd.children.first().map(|&c| (c, nd.at)))
        else {
            return false;
        };
        if let Some(root) = self.node_mut(0) {
            root.children.clear();
            root.children.push(next);
            root.active_child = Some(next);
            root.at = oldest_at;
        }
        if let Some(nd) = self.node_mut(next) {
            nd.parent = Some(0);
        }
        #[expect(
            clippy::indexing_slicing,
            reason = "oldest was validated as a live node via self.node(oldest)"
        )]
        {
            self.nodes[oldest] = None;
        }
        self.live_count = self.live_count.saturating_sub(1);
        true
    }
}
