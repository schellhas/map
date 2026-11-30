//! Tracks which tiles are in memory and plans loading, drawing and eviction per frame.
//!
//! Drawing rule: every wanted tile is drawn itself when resident, otherwise by
//! its nearest resident ancestor (a coarser stand-in). A drawn tile that has a
//! drawn ancestor is dropped, because the ancestor already covers its area and
//! a tile holds everything its descendants hold. The result never has holes and
//! never overlaps; detail replaces a stand-in once all wanted tiles under it
//! are resident.

use crate::select::TileIndex;
use maptiles::TileId;
use std::collections::{BTreeSet, HashMap, HashSet};

/// Most new load requests handed out per [`Residency::plan`] call.
pub const MAX_NEW_REQUESTS_PER_FRAME: usize = 16;

/// What the renderer and loader should do this frame.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Plan {
    /// Tiles to start loading, coarse to fine. They are pending from now on.
    pub to_load: Vec<TileId>,
    /// Resident tiles to draw, ordered by level then position; never overlapping.
    pub draw: Vec<TileId>,
    /// Tiles dropped from memory this call.
    pub to_evict: Vec<TileId>,
}

#[derive(Clone, Copy, Debug)]
enum State {
    Pending,
    Failed,
    Resident { last_used: u64 },
}

/// Bookkeeping for tiles in memory, bounded by a tile-count capacity.
pub struct Residency {
    capacity_tiles: usize,
    frame: u64,
    tiles: HashMap<TileId, State>,
}

impl Residency {
    #[must_use]
    pub fn new(capacity_tiles: usize) -> Self {
        Self {
            capacity_tiles,
            frame: 0,
            tiles: HashMap::new(),
        }
    }

    /// Plans one frame for the `wanted` tiles (as chosen by `select_tiles`).
    /// Call once per frame.
    pub fn plan(&mut self, index: &impl TileIndex, wanted: &[TileId]) -> Plan {
        self.frame += 1;
        let draw = self.draw_set(wanted);
        for &id in wanted.iter().chain(&draw) {
            self.touch(id);
        }
        let to_load = self.request_loads(index, wanted);
        let protected: HashSet<TileId> = wanted.iter().chain(&draw).copied().collect();
        let to_evict = self.evict_over_capacity(&protected);
        Plan {
            to_load,
            draw,
            to_evict,
        }
    }

    /// The loader finished `id`; it becomes resident (even if it was not pending).
    pub fn mark_loaded(&mut self, id: TileId) {
        self.tiles.insert(
            id,
            State::Resident {
                last_used: self.frame,
            },
        );
    }

    /// Loading `id` failed; it is never requested again.
    pub fn mark_failed(&mut self, id: TileId) {
        if !self.is_resident(id) {
            self.tiles.insert(id, State::Failed);
        }
    }

    #[must_use]
    pub fn is_resident(&self, id: TileId) -> bool {
        matches!(self.tiles.get(&id), Some(State::Resident { .. }))
    }

    #[must_use]
    pub fn resident_count(&self) -> usize {
        self.tiles
            .values()
            .filter(|state| matches!(state, State::Resident { .. }))
            .count()
    }

    fn touch(&mut self, id: TileId) {
        if let Some(State::Resident { last_used }) = self.tiles.get_mut(&id) {
            *last_used = self.frame;
        }
    }

    /// The tile itself if resident, else its nearest resident ancestor.
    fn stand_in(&self, id: TileId) -> Option<TileId> {
        std::iter::successors(Some(id), TileId::parent).find(|&t| self.is_resident(t))
    }

    fn draw_set(&self, wanted: &[TileId]) -> Vec<TileId> {
        let stand_ins: BTreeSet<TileId> =
            wanted.iter().filter_map(|&id| self.stand_in(id)).collect();
        stand_ins
            .iter()
            .copied()
            .filter(|&id| {
                !std::iter::successors(id.parent(), TileId::parent).any(|a| stand_ins.contains(&a))
            })
            .collect()
    }

    /// Unknown wanted tiles and their existing ancestors, coarse to fine, capped.
    fn request_loads(&mut self, index: &impl TileIndex, wanted: &[TileId]) -> Vec<TileId> {
        let missing: BTreeSet<TileId> = wanted
            .iter()
            .filter(|&&id| !self.is_resident(id))
            .flat_map(|&id| std::iter::successors(Some(id), TileId::parent))
            .filter(|&id| index.contains(id) && !self.tiles.contains_key(&id))
            .collect();
        let mut by_level: Vec<TileId> = missing.into_iter().collect();
        by_level.sort_by_key(|id| id.level); // stable: ties keep (x, y) order
        by_level.truncate(MAX_NEW_REQUESTS_PER_FRAME);
        for &id in &by_level {
            self.tiles.insert(id, State::Pending);
        }
        by_level
    }

    /// Removes the least recently used unprotected tiles until within capacity.
    fn evict_over_capacity(&mut self, protected: &HashSet<TileId>) -> Vec<TileId> {
        let excess = self.resident_count().saturating_sub(self.capacity_tiles);
        let mut candidates: Vec<(u64, TileId)> = self
            .tiles
            .iter()
            .filter_map(|(&id, state)| match state {
                State::Resident { last_used } if !protected.contains(&id) => Some((*last_used, id)),
                _ => None,
            })
            .collect();
        candidates.sort_unstable();
        let evicted: Vec<TileId> = candidates
            .into_iter()
            .take(excess)
            .map(|(_, id)| id)
            .collect();
        for id in &evicted {
            self.tiles.remove(id);
        }
        evicted
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tile(level: u8, x: u32, y: u32) -> TileId {
        TileId { level, x, y }
    }

    /// An index holding `leaf` and all its ancestors.
    fn chain_index(leaf: TileId) -> HashSet<TileId> {
        std::iter::successors(Some(leaf), TileId::parent).collect()
    }

    fn load_all(residency: &mut Residency, tiles: &[TileId]) {
        for &id in tiles {
            residency.mark_loaded(id);
        }
    }

    #[test]
    fn nothing_resident_requests_the_wanted_tile_and_its_ancestors_coarse_first() {
        let leaf = tile(3, 5, 2);
        let mut residency = Residency::new(100);
        let plan = residency.plan(&chain_index(leaf), &[leaf]);
        assert_eq!(
            plan.to_load,
            vec![tile(0, 0, 0), tile(1, 1, 0), tile(2, 2, 1), leaf]
        );
        assert!(plan.draw.is_empty() && plan.to_evict.is_empty());
    }

    #[test]
    fn ancestors_missing_from_the_index_are_not_requested() {
        let leaf = tile(2, 3, 1);
        let index: HashSet<TileId> = [leaf].into();
        let plan = Residency::new(10).plan(&index, &[leaf]);
        assert_eq!(plan.to_load, vec![leaf]);
    }

    #[test]
    fn coarse_ancestor_stands_in_until_all_wanted_children_are_loaded() {
        let parent = tile(1, 2, 0);
        let [a, b, ..] = parent.children();
        let index: HashSet<TileId> = [parent, a, b].into();
        let mut residency = Residency::new(100);
        residency.mark_loaded(parent);
        residency.mark_loaded(a);
        assert_eq!(residency.plan(&index, &[a, b]).draw, vec![parent]);
        residency.mark_loaded(b);
        assert_eq!(residency.plan(&index, &[a, b]).draw, vec![a, b]);
    }

    #[test]
    fn nearest_resident_ancestor_is_used() {
        let leaf = tile(3, 5, 2);
        let mut residency = Residency::new(100);
        load_all(&mut residency, &[tile(0, 0, 0), tile(2, 2, 1)]);
        assert_eq!(
            residency.plan(&chain_index(leaf), &[leaf]).draw,
            vec![tile(2, 2, 1)]
        );
    }

    #[test]
    fn draw_is_deduplicated_and_ordered() {
        let parent = tile(1, 0, 0);
        let [a, b, c, _] = parent.children();
        let other = tile(1, 3, 1);
        let index: HashSet<TileId> = [parent, a, b, c, other].into();
        let mut residency = Residency::new(100);
        load_all(&mut residency, &[parent, other]);
        let plan = residency.plan(&index, &[a, b, c, other]);
        assert_eq!(plan.draw, vec![parent, other]);
    }

    #[test]
    fn requests_are_capped_per_frame_and_never_repeated() {
        let wanted: Vec<TileId> = (0..40).map(|x| tile(6, x, 3)).collect();
        let index: HashSet<TileId> = wanted.iter().copied().collect();
        let mut residency = Residency::new(1000);
        let first = residency.plan(&index, &wanted).to_load;
        assert_eq!(first.len(), MAX_NEW_REQUESTS_PER_FRAME);
        let second = residency.plan(&index, &wanted).to_load;
        assert_eq!(second.len(), MAX_NEW_REQUESTS_PER_FRAME);
        assert!(second.iter().all(|id| !first.contains(id)));
        let third = residency.plan(&index, &wanted).to_load;
        assert_eq!(third.len(), 40 - 2 * MAX_NEW_REQUESTS_PER_FRAME);
        assert_eq!(residency.plan(&index, &wanted).to_load, []);
    }

    #[test]
    fn failed_tiles_are_not_retried_and_fall_back_to_ancestors() {
        let leaf = tile(2, 3, 1);
        let index = chain_index(leaf);
        let mut residency = Residency::new(100);
        residency.plan(&index, &[leaf]);
        residency.mark_loaded(leaf.parent().unwrap());
        residency.mark_failed(leaf);
        let plan = residency.plan(&index, &[leaf]);
        assert_eq!(plan.to_load, []);
        assert_eq!(plan.draw, vec![leaf.parent().unwrap()]);
        assert!(!residency.is_resident(leaf));
    }

    #[test]
    fn evicts_least_recently_used_first() {
        let (a, b, c, d) = (tile(4, 0, 0), tile(4, 1, 0), tile(4, 2, 0), tile(4, 3, 0));
        let index: HashSet<TileId> = [a, b, c, d].into();
        let mut residency = Residency::new(3);
        load_all(&mut residency, &[a, b, c]);
        residency.plan(&index, &[a, b, c]); // frame 1: all used
        residency.plan(&index, &[b, c]); // frame 2: a is stale
        residency.plan(&index, &[c]); // frame 3: b is staler than c
        residency.mark_loaded(d);
        let plan = residency.plan(&index, &[c, d]);
        assert_eq!(plan.to_evict, vec![a]);
        assert_eq!(residency.resident_count(), 3);
        assert!(!residency.is_resident(a) && residency.is_resident(b));
    }

    #[test]
    fn eviction_never_touches_wanted_or_drawn_tiles() {
        let leaf = tile(2, 3, 1);
        let parent = leaf.parent().unwrap();
        let stale = tile(5, 9, 9);
        let index: HashSet<TileId> = [leaf, parent, stale].into();
        let mut residency = Residency::new(1);
        load_all(&mut residency, &[stale, parent]);
        let plan = residency.plan(&index, &[leaf]);
        assert_eq!(plan.to_evict, vec![stale]);
        assert_eq!(plan.draw, vec![parent]);
        // Over capacity but everything left is in use: nothing more is evicted.
        residency.mark_loaded(leaf);
        let plan = residency.plan(&index, &[leaf]);
        assert_eq!(plan.to_evict, vec![parent]);
    }

    #[test]
    fn pending_tiles_are_not_evicted_and_evicted_tiles_can_return() {
        let (a, b) = (tile(3, 0, 0), tile(3, 1, 0));
        let index: HashSet<TileId> = [a, b].into();
        let mut residency = Residency::new(1);
        residency.mark_loaded(a);
        assert_eq!(residency.plan(&index, &[b]).to_load, vec![b]); // b pending, a stale
        assert_eq!(residency.resident_count(), 1);
        residency.mark_loaded(b);
        assert_eq!(residency.plan(&index, &[b]).to_evict, vec![a]);
        assert_eq!(residency.plan(&index, &[a]).to_load, vec![a]);
    }

    #[test]
    fn mark_loaded_for_unknown_tile_is_robust() {
        let mut residency = Residency::new(2);
        let id = tile(9, 1, 1);
        residency.mark_loaded(id);
        residency.mark_loaded(id);
        assert!(residency.is_resident(id));
        assert_eq!(residency.resident_count(), 1);
        residency.mark_failed(id); // a resident tile stays resident
        assert!(residency.is_resident(id));
    }

    #[test]
    fn repeated_plans_are_stable() {
        let leaf = tile(2, 3, 1);
        let index = chain_index(leaf);
        let mut residency = Residency::new(10);
        residency.plan(&index, &[leaf]);
        load_all(&mut residency, &[leaf, tile(0, 0, 0)]);
        let first = residency.plan(&index, &[leaf]);
        let second = residency.plan(&index, &[leaf]);
        assert_eq!(first.draw, vec![leaf]);
        assert_eq!(first.draw, second.draw);
        assert!(second.to_load.is_empty() && second.to_evict.is_empty());
    }
}
