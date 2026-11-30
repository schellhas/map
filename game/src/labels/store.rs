//! The labels of the tiles that are loaded.

use std::collections::HashMap;

use mapmesh::Label;
use maptiles::TileId;

#[derive(Default)]
pub struct LabelStore {
    by_tile: HashMap<TileId, Vec<Label>>,
}

impl LabelStore {
    /// Remembers the labels of tile `id` (replacing earlier ones); tiles without labels are not kept.
    pub fn insert(&mut self, id: TileId, labels: &[Label]) {
        if labels.is_empty() {
            self.by_tile.remove(&id);
        } else {
            self.by_tile.insert(id, labels.to_vec());
        }
    }

    pub fn remove(&mut self, id: TileId) {
        self.by_tile.remove(&id);
    }

    /// The labels of the tiles in `draw`. A drawn tile already holds every label its zoom level
    /// should show, so nothing else is needed for the right density.
    pub fn of_tiles<'a>(&'a self, draw: &'a [TileId]) -> impl Iterator<Item = &'a Label> {
        draw.iter().filter_map(|id| self.by_tile.get(id)).flatten()
    }
}

#[cfg(test)]
mod tests {
    use mapdata::{LonLat, Names, PlaceClass};
    use mapmesh::LabelKind;

    use super::*;

    fn label(name: &str) -> Label {
        Label {
            kind: LabelKind::Place(PlaceClass::Town),
            names: Names {
                local: name.to_owned(),
                english: None,
            },
            anchor: Some(LonLat { lon: 0.0, lat: 0.0 }),
            along: None,
            outline: Vec::new(),
        }
    }

    fn tile(x: u32) -> TileId {
        TileId::roots()[x as usize]
    }

    #[test]
    fn only_the_labels_of_drawn_tiles_come_back() {
        let mut store = LabelStore::default();
        store.insert(tile(0), &[label("a"), label("b")]);
        store.insert(tile(1), &[label("c")]);
        let names = |draw: &[TileId]| -> Vec<String> {
            store
                .of_tiles(draw)
                .map(|l| l.names.local.clone())
                .collect()
        };
        assert_eq!(names(&[tile(0)]), ["a", "b"]);
        assert_eq!(names(&[tile(1), tile(0)]), ["c", "a", "b"]);
        assert_eq!(names(&[]), Vec::<String>::new());
    }

    #[test]
    fn removed_or_emptied_tiles_show_nothing() {
        let mut store = LabelStore::default();
        store.insert(tile(0), &[label("a")]);
        store.remove(tile(0));
        assert_eq!(store.of_tiles(&[tile(0)]).count(), 0);
        store.insert(tile(1), &[label("c")]);
        store.insert(tile(1), &[]);
        assert_eq!(store.of_tiles(&[tile(1)]).count(), 0);
    }
}
