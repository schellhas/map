use super::Id;
use crate::geom::Point;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RailKind {
    Tram,
    Regional,
    Freight,
}

/// Distance between the centres of two neighbouring tracks, in metres.
pub const TRACK_SPACING_M: f32 = 5.0;
/// Extra width of the gravel bed on each side of the outer tracks.
pub const BED_MARGIN_M: f32 = 2.5;

#[derive(Clone, Debug, PartialEq)]
pub struct Rail {
    pub id: Id,
    pub kind: RailKind,
    /// How many tracks run side by side.
    pub tracks: u8,
    pub electrified: bool,
    pub speed_limit_kmh: u16,
    /// 0 (ruined) to 1 (new).
    pub condition: f32,
    pub path: Vec<Point>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StationKind {
    Halt,
    Regional,
    Terminus,
    Freight,
}

/// A station sits on a rail.
#[derive(Clone, Debug, PartialEq)]
pub struct Station {
    pub id: Id,
    pub name: String,
    pub rail: Id,
    pub position: Point,
    pub kind: StationKind,
    pub platforms: u8,
    pub passengers_per_hour: u32,
}

impl Rail {
    /// Width of the gravel bed that carries all tracks.
    pub fn bed_width_m(&self) -> f32 {
        f32::from(self.tracks.saturating_sub(1)) * TRACK_SPACING_M + 2.0 * BED_MARGIN_M
    }

    /// Distance of every track from the middle of the rail, e.g. -2.5 and 2.5 for two tracks.
    pub fn track_offsets_m(&self) -> Vec<f32> {
        let n = usize::from(self.tracks);
        (0..n).map(|i| (i as f32 - (n as f32 - 1.0) / 2.0) * TRACK_SPACING_M).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rail(tracks: u8) -> Rail {
        Rail { id: Id(1), kind: RailKind::Regional, tracks, electrified: true, speed_limit_kmh: 100, condition: 1.0, path: vec![] }
    }

    #[test]
    fn tracks_lie_side_by_side_around_the_middle() {
        assert_eq!(rail(1).track_offsets_m(), vec![0.0]);
        assert_eq!(rail(2).track_offsets_m(), vec![-2.5, 2.5]);
        assert_eq!(rail(3).track_offsets_m(), vec![-5.0, 0.0, 5.0]);
    }

    #[test]
    fn the_bed_is_wider_with_more_tracks() {
        assert!(rail(2).bed_width_m() > rail(1).bed_width_m());
        assert_eq!(rail(2).bed_width_m(), TRACK_SPACING_M + 2.0 * BED_MARGIN_M);
    }
}
