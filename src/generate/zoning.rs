//! What gets built in which kind of district: density, height, plot size and use.

use crate::world::{DistrictKind, Usage};

pub struct Character {
    /// Share of the plots that get a building.
    pub occupancy: f32,
    /// Fewest and most floors.
    pub floors: (u8, u8),
    /// Typical plot size in metres: along the street and into the block.
    pub plot_m: (f32, f32),
    /// How much of its plot a building covers, from the least to the most.
    pub cover: (f32, f32),
    /// Oldest and youngest building in years.
    pub age_years: (u16, u16),
    /// Chance that a block becomes a park instead of being built on.
    pub park_chance: f32,
    pub uses: &'static [(Usage, u32)],
}

/// What to build, with the numbers that decide it. A district kind has a `Character`, and the map
/// creator makes its own style from its settings.
pub struct Style<'a> {
    /// Share of the plots that get a building.
    pub occupancy: f32,
    pub floors: (u8, u8),
    /// Typical plot size in metres: along the street and into the block.
    pub plot_m: (f32, f32),
    /// How much of its plot a building covers, from the least to the most.
    pub cover: (f32, f32),
    pub age_years: (u16, u16),
    /// Chance that a block becomes a park instead of being built on.
    pub park_chance: f32,
    pub uses: &'a [(Usage, u32)],
    /// The range of the condition (0 ruined to 1 new) and of the quality (0 shabby to 1 posh).
    pub condition: (f32, f32),
    pub quality: (f32, f32),
}

impl Character {
    pub fn style(&self) -> Style<'_> {
        Style {
            occupancy: self.occupancy,
            floors: self.floors,
            plot_m: self.plot_m,
            cover: self.cover,
            age_years: self.age_years,
            park_chance: self.park_chance,
            uses: self.uses,
            condition: (0.5, 1.0),
            quality: (0.3, 0.8),
        }
    }
}

pub fn character(kind: DistrictKind) -> &'static Character {
    match kind {
        DistrictKind::Centre => &CENTRE,
        DistrictKind::Commerce => &COMMERCE,
        DistrictKind::Government => &GOVERNMENT,
        DistrictKind::OldTown => &OLD_TOWN,
        DistrictKind::Housing => &HOUSING,
        DistrictKind::Industry => &INDUSTRY,
        DistrictKind::Suburb => &SUBURB,
    }
}

static CENTRE: Character = Character {
    occupancy: 1.0,
    floors: (10, 40),
    plot_m: (30.0, 27.0),
    cover: (0.8, 0.98),
    age_years: (2, 90),
    park_chance: 0.0,
    uses: &[
        (Usage::Office, 42),
        (Usage::Commerce, 30),
        (Usage::Housing, 12),
        (Usage::Culture, 6),
        (Usage::Civic, 4),
        (Usage::Education, 3),
        (Usage::Health, 3),
    ],
};

static COMMERCE: Character = Character {
    occupancy: 0.9,
    floors: (4, 16),
    plot_m: (24.0, 22.0),
    cover: (0.75, 0.95),
    age_years: (5, 90),
    park_chance: 0.03,
    uses: &[
        (Usage::Commerce, 50),
        (Usage::Office, 25),
        (Usage::Housing, 14),
        (Usage::Culture, 5),
        (Usage::Health, 3),
        (Usage::Education, 3),
    ],
};

static GOVERNMENT: Character = Character {
    occupancy: 0.65,
    floors: (3, 8),
    plot_m: (60.0, 46.0),
    cover: (0.6, 0.85),
    age_years: (10, 160),
    park_chance: 0.07,
    uses: &[
        (Usage::Civic, 55),
        (Usage::Office, 20),
        (Usage::Culture, 8),
        (Usage::Education, 7),
        (Usage::Health, 5),
        (Usage::Housing, 5),
    ],
};

static OLD_TOWN: Character = Character {
    occupancy: 0.92,
    floors: (3, 6),
    plot_m: (14.0, 14.0),
    cover: (0.8, 0.97),
    age_years: (60, 220),
    park_chance: 0.04,
    uses: &[
        (Usage::Housing, 40),
        (Usage::Commerce, 30),
        (Usage::Culture, 12),
        (Usage::Civic, 6),
        (Usage::Education, 6),
        (Usage::Health, 3),
        (Usage::Office, 3),
    ],
};

static HOUSING: Character = Character {
    occupancy: 0.82,
    floors: (3, 8),
    plot_m: (19.0, 17.0),
    cover: (0.7, 0.93),
    age_years: (10, 100),
    park_chance: 0.05,
    uses: &[
        (Usage::Housing, 80),
        (Usage::Commerce, 8),
        (Usage::Education, 5),
        (Usage::Health, 4),
        (Usage::Civic, 3),
    ],
};

static INDUSTRY: Character = Character {
    occupancy: 0.65,
    floors: (1, 3),
    plot_m: (70.0, 48.0),
    cover: (0.6, 0.9),
    age_years: (10, 110),
    park_chance: 0.0,
    uses: &[
        (Usage::Industry, 86),
        (Usage::Office, 5),
        (Usage::Commerce, 5),
        (Usage::Civic, 2),
        (Usage::Health, 2),
    ],
};

static SUBURB: Character = Character {
    occupancy: 0.62,
    floors: (1, 3),
    plot_m: (24.0, 22.0),
    cover: (0.45, 0.7),
    age_years: (2, 60),
    park_chance: 0.05,
    uses: &[
        (Usage::Housing, 88),
        (Usage::Commerce, 4),
        (Usage::Education, 4),
        (Usage::Health, 2),
        (Usage::Civic, 2),
    ],
};

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [DistrictKind; 7] = [
        DistrictKind::Centre,
        DistrictKind::Commerce,
        DistrictKind::Government,
        DistrictKind::OldTown,
        DistrictKind::Housing,
        DistrictKind::Industry,
        DistrictKind::Suburb,
    ];

    #[test]
    fn every_character_is_sane() {
        for kind in ALL {
            let c = character(kind);
            assert!((0.0..=1.0).contains(&c.occupancy) && c.floors.0 >= 1 && c.floors.0 <= c.floors.1, "{kind:?}");
            assert!(c.cover.0 < c.cover.1 && c.cover.1 <= 1.0 && c.age_years.0 < c.age_years.1, "{kind:?}");
            assert!(!c.uses.is_empty() && c.uses.iter().all(|(_, w)| *w > 0), "{kind:?}");
        }
    }

    #[test]
    fn the_centre_is_taller_and_denser_than_the_suburbs() {
        let (centre, suburb) = (character(DistrictKind::Centre), character(DistrictKind::Suburb));
        assert!(centre.floors.1 > 5 * suburb.floors.1);
        assert!(centre.occupancy > suburb.occupancy);
        assert!(centre.cover.0 > suburb.cover.1);
    }

    #[test]
    fn industry_has_the_biggest_plots_and_the_old_town_the_smallest() {
        let area = |k| character(k).plot_m.0 * character(k).plot_m.1;
        assert!(ALL.iter().all(|&k| area(k) <= area(DistrictKind::Industry)));
        assert!(ALL.iter().all(|&k| area(k) >= area(DistrictKind::OldTown)));
    }
}
