//! What map features are made of. Meshes carry a [`Role`] per vertex, not a colour: the renderer's
//! theme decides what each role looks like, so themes switch without rebuilding any geometry.

use mapdata::RoadClass;

use crate::vertex::Paint;

/// Height used for buildings that have no `height` / `building:levels` data.
pub const DEFAULT_BUILDING_HEIGHT_M: f64 = 8.0;

/// What a piece of geometry represents. The discriminant is the palette slot in the renderer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Role {
    Land,
    Water,
    WaterLine,
    Green,
    Roof,
    Wall,
    BoundaryCountry,
    BoundaryRegion,
    BoundaryDistrict,
    BoundaryLocal,
    RoadMotorway,
    RoadTrunk,
    RoadPrimary,
    RoadSecondary,
    RoadTertiary,
    RoadResidential,
    RoadService,
    RoadPath,
    /// The outline of the selected thing.
    Highlight,
}

impl Role {
    /// Every role, in palette order.
    pub const ALL: [Role; 19] = [
        Role::Land,
        Role::Water,
        Role::WaterLine,
        Role::Green,
        Role::Roof,
        Role::Wall,
        Role::BoundaryCountry,
        Role::BoundaryRegion,
        Role::BoundaryDistrict,
        Role::BoundaryLocal,
        Role::RoadMotorway,
        Role::RoadTrunk,
        Role::RoadPrimary,
        Role::RoadSecondary,
        Role::RoadTertiary,
        Role::RoadResidential,
        Role::RoadService,
        Role::RoadPath,
        Role::Highlight,
    ];

    /// The palette slot of this role.
    #[must_use]
    pub const fn slot(self) -> usize {
        self as usize
    }

    #[must_use]
    pub fn road(class: RoadClass) -> Self {
        match class {
            RoadClass::Motorway => Self::RoadMotorway,
            RoadClass::Trunk => Self::RoadTrunk,
            RoadClass::Primary => Self::RoadPrimary,
            RoadClass::Secondary => Self::RoadSecondary,
            RoadClass::Tertiary => Self::RoadTertiary,
            RoadClass::Residential => Self::RoadResidential,
            RoadClass::Service => Self::RoadService,
            RoadClass::Path => Self::RoadPath,
        }
    }

    /// Country borders are the strongest, the finest administrative levels the weakest.
    #[must_use]
    pub fn boundary(admin_level: u8) -> Self {
        match admin_level {
            0..=2 => Self::BoundaryCountry,
            3..=4 => Self::BoundaryRegion,
            5..=6 => Self::BoundaryDistrict,
            _ => Self::BoundaryLocal,
        }
    }
}

/// Brightness factors are stored in hundredths: `SHADE_UNIT` means "as the theme says".
pub const SHADE_UNIT: u8 = 100;

/// The paint of a vertex: its role and a brightness factor (1.0 = unchanged).
#[must_use]
pub fn paint(role: Role, shade: f64) -> Paint {
    let hundredths = (shade * f64::from(SHADE_UNIT)).round().clamp(0.0, 255.0) as u8;
    [role as u8, hundredths, 0, 0]
}

/// The paint of a vertex in its role's plain colour.
#[must_use]
pub fn plain(role: Role) -> Paint {
    paint(role, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slots_follow_the_order_of_all() {
        for (index, role) in Role::ALL.into_iter().enumerate() {
            assert_eq!(role.slot(), index);
        }
    }

    #[test]
    fn every_road_class_has_its_own_role() {
        let classes = [
            RoadClass::Motorway,
            RoadClass::Trunk,
            RoadClass::Primary,
            RoadClass::Secondary,
            RoadClass::Tertiary,
            RoadClass::Residential,
            RoadClass::Service,
            RoadClass::Path,
        ];
        let mut slots: Vec<usize> = classes.map(|c| Role::road(c).slot()).to_vec();
        slots.dedup();
        assert_eq!(slots.len(), classes.len());
    }

    #[test]
    fn finer_boundaries_get_weaker_roles() {
        let levels = [2, 4, 6, 8];
        for pair in levels.windows(2) {
            assert!(Role::boundary(pair[0]).slot() < Role::boundary(pair[1]).slot());
        }
        assert_eq!(Role::boundary(255), Role::boundary(8));
    }

    #[test]
    fn paint_stores_role_and_shade() {
        assert_eq!(paint(Role::Wall, 0.55), [Role::Wall as u8, 55, 0, 0]);
        assert_eq!(plain(Role::Land)[1], SHADE_UNIT);
        assert_eq!(paint(Role::Wall, 9.0)[1], 255, "saturates");
    }
}
