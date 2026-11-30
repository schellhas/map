//! Tile addressing: a pyramid of square degree cells.

use mapdata::feature::{Bbox, LonLat};

/// Finest level; its cells are about 1.2 km wide.
pub const MAX_LEVEL: u8 = 14;

const WORLD_HEIGHT_DEG: f64 = 180.0;

/// A cell of the pyramid. Level `L` has `2^(L+1)` columns and `2^L` rows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TileId {
    pub level: u8,
    pub x: u32,
    pub y: u32,
}

impl TileId {
    /// The two level-0 cells (west and east hemisphere).
    #[must_use]
    pub fn roots() -> [TileId; 2] {
        [
            TileId {
                level: 0,
                x: 0,
                y: 0,
            },
            TileId {
                level: 0,
                x: 1,
                y: 0,
            },
        ]
    }

    /// The tile of `level` containing `p`; points on the far edges fall into the last cell.
    ///
    /// # Panics
    /// If `level` exceeds [`MAX_LEVEL`].
    #[must_use]
    pub fn at(level: u8, p: LonLat) -> TileId {
        assert!(level <= MAX_LEVEL, "level {level} exceeds MAX_LEVEL");
        let cell = Self::cell_deg(level);
        TileId {
            level,
            x: cell_index((p.lon + 180.0) / cell, columns(level)),
            y: cell_index((p.lat + 90.0) / cell, rows(level)),
        }
    }

    /// Nominal cell bounds in degrees.
    #[must_use]
    pub fn bounds(&self) -> Bbox {
        let cell = Self::cell_deg(self.level);
        let min_lon = f64::from(self.x) * cell - 180.0;
        let min_lat = f64::from(self.y) * cell - 90.0;
        Bbox {
            min_lon,
            min_lat,
            max_lon: min_lon + cell,
            max_lat: min_lat + cell,
        }
    }

    #[must_use]
    pub fn center(&self) -> LonLat {
        self.bounds().center()
    }

    #[must_use]
    pub fn parent(&self) -> Option<TileId> {
        (self.level > 0).then(|| TileId {
            level: self.level - 1,
            x: self.x / 2,
            y: self.y / 2,
        })
    }

    /// The four cells one level down (south-west, south-east, north-west, north-east).
    #[must_use]
    pub fn children(&self) -> [TileId; 4] {
        let (level, x, y) = (self.level + 1, self.x * 2, self.y * 2);
        [
            TileId { level, x, y },
            TileId { level, x: x + 1, y },
            TileId { level, x, y: y + 1 },
            TileId {
                level,
                x: x + 1,
                y: y + 1,
            },
        ]
    }

    /// Edge length of a cell in degrees.
    #[must_use]
    pub fn cell_deg(level: u8) -> f64 {
        WORLD_HEIGHT_DEG / f64::from(1u32 << level)
    }

    /// Whether the id addresses an existing cell.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        self.level <= MAX_LEVEL && self.x < columns(self.level) && self.y < rows(self.level)
    }
}

fn columns(level: u8) -> u32 {
    1 << (level + 1)
}

fn rows(level: u8) -> u32 {
    1 << level
}

fn cell_index(position: f64, count: u32) -> u32 {
    (position.floor().max(0.0) as u32).min(count - 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(lon: f64, lat: f64) -> LonLat {
        LonLat { lon, lat }
    }

    #[test]
    fn at_and_bounds_round_trip() {
        for level in [0, 1, 5, 10, MAX_LEVEL] {
            for point in [
                p(8.8, 53.07),
                p(-122.4, 37.8),
                p(0.0, 0.0),
                p(-179.9, -89.9),
            ] {
                let id = TileId::at(level, point);
                assert!(id.is_valid());
                assert!(id.bounds().contains(point), "{id:?} must contain {point:?}");
                assert_eq!(TileId::at(level, id.center()), id);
            }
        }
    }

    #[test]
    fn far_edges_clamp_into_last_cell() {
        let id = TileId::at(3, p(180.0, 90.0));
        assert_eq!((id.x, id.y), (15, 7));
        assert_eq!(
            TileId::at(3, p(-180.0, -90.0)),
            TileId {
                level: 3,
                x: 0,
                y: 0
            }
        );
        assert!(TileId::at(0, p(1000.0, -1000.0)).is_valid());
    }

    #[test]
    fn cell_size_halves_per_level() {
        assert_eq!(TileId::cell_deg(0), 180.0);
        assert_eq!(TileId::cell_deg(1), 90.0);
        assert!((TileId::cell_deg(MAX_LEVEL) - 0.010_986).abs() < 1e-5);
    }

    #[test]
    fn parent_and_children_are_inverse() {
        let id = TileId {
            level: 4,
            x: 11,
            y: 6,
        };
        for child in id.children() {
            assert_eq!(child.level, 5);
            assert_eq!(child.parent(), Some(id));
            assert!(id.bounds().contains(child.center()));
        }
        assert_eq!(TileId::roots()[0].parent(), None);
    }

    #[test]
    fn roots_cover_the_globe() {
        let [west, east] = TileId::roots().map(|t| t.bounds());
        assert_eq!((west.min_lon, west.max_lon), (-180.0, 0.0));
        assert_eq!((east.min_lon, east.max_lon), (0.0, 180.0));
        for b in [west, east] {
            assert_eq!((b.min_lat, b.max_lat), (-90.0, 90.0));
        }
    }

    #[test]
    fn invalid_ids_are_detected() {
        assert!(
            !TileId {
                level: 0,
                x: 2,
                y: 0
            }
            .is_valid()
        );
        assert!(
            !TileId {
                level: 1,
                x: 0,
                y: 2
            }
            .is_valid()
        );
        assert!(
            !TileId {
                level: MAX_LEVEL + 1,
                x: 0,
                y: 0
            }
            .is_valid()
        );
    }

    #[test]
    #[should_panic(expected = "exceeds MAX_LEVEL")]
    fn at_rejects_too_deep_levels() {
        let _ = TileId::at(MAX_LEVEL + 1, p(0.0, 0.0));
    }
}
