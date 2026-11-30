//! Unique names, drawn without replacement from a shuffled pool of prefix + suffix combinations.

use crate::rng::Rng;
use crate::world::DistrictKind;

const CITY_PREFIXES: &[&str] = &["Bright", "Oak", "Stone", "Elder", "Kettle"];
const CITY_SUFFIXES: &[&str] = &["water", "ford", "haven", "bridge"];

const DISTRICT_PREFIXES: &[&str] = &[
    "Grey", "North", "South", "East", "West", "High", "Low", "New", "Crown", "Kings", "Queens", "Anchor", "Harbour", "Elm",
];

const WARD_PREFIXES: &[&str] = &[
    "Mill", "Kettle", "Cooper", "Tanner", "Baker", "Salt", "Willow", "Alder", "Thistle", "Fennel", "Lark", "Heron", "Ash",
    "Briar", "Cedar", "Dapple", "Fox", "Garnet", "Hollow", "Ivy",
];
const WARD_SUFFIXES: &[&str] = &["Row", "Fold", "Green", "Court", "Walk", "Cross"];

const STREET_PREFIXES: &[&str] = &[
    "Anchor", "Bell", "Crow", "Dove", "Ember", "Flint", "Glass", "Hazel", "Iron", "Juniper", "Lantern", "Maple", "Nettle",
    "Orchard", "Pebble", "Quill", "Raven", "Sage", "Thorn", "Violet", "Amber", "Birch", "Copper", "Daisy", "Elder", "Fern",
    "Goose", "Holly", "Indigo", "Jasper", "Kestrel", "Linden", "Moss", "Nutmeg", "Oriole", "Poppy", "Quartz", "Rowan",
    "Sorrel", "Tansy", "Umber", "Vesper", "Wren", "Yarrow", "Zinnia", "Barley", "Clover", "Dusk",
];
const STREET_SUFFIXES: &[&str] = &["Street", "Lane", "Road", "Way", "Row"];

const AVENUE_PREFIXES: &[&str] = &[
    "Grand", "Royal", "Crown", "Sovereign", "Victory", "Liberty", "Union", "Regent", "Empire", "Republic", "Concord", "Heritage",
];
const AVENUE_SUFFIXES: &[&str] = &["Avenue", "Boulevard"];

/// Streets that belong to one ward are named after it, with one of these endings.
pub const MINOR_STREET_SUFFIXES: [&str; 8] = ["Street", "Lane", "Mews", "Way", "Path", "Rise", "Terrace", "Passage"];

pub const RIVER_NAME: &str = "Silverrun";
pub const SEA_NAME: &str = "Grey Sea";
pub const LAKE_NAME: &str = "Mirror Lake";
const HIGHWAY_NAMES: [&str; 4] = ["Orbital Motorway", "Northern Trunk Road", "Western Trunk Road", "Coast Road"];

/// A pool of names that never repeats.
struct Namer {
    pool: Vec<String>,
    taken: usize,
}

impl Namer {
    fn new(rng: &mut Rng, prefixes: &[&str], suffixes: &[&str]) -> Self {
        let mut pool: Vec<String> = prefixes
            .iter()
            .flat_map(|p| suffixes.iter().map(move |s| format!("{p} {s}")))
            .collect();
        rng.shuffle(&mut pool);
        Self { pool, taken: 0 }
    }

    /// The next name. When the pool is used up it starts again with a number: "Bell Lane 2".
    fn take(&mut self) -> String {
        let (round, at) = (self.taken / self.pool.len(), self.taken % self.pool.len());
        self.taken += 1;
        if round == 0 { self.pool[at].clone() } else { format!("{} {}", self.pool[at], round + 1) }
    }
}

/// The word that ends the name of a district of this kind.
fn district_suffixes(kind: DistrictKind) -> &'static [&'static str] {
    match kind {
        DistrictKind::Centre => &["Centre", "Exchange", "Square"],
        DistrictKind::Commerce => &["Market", "Arcade", "Mile"],
        DistrictKind::Government => &["Hill", "Chambers", "Quarter"],
        DistrictKind::OldTown => &["Old Town", "Cross", "Gate"],
        DistrictKind::Housing => &["Gardens", "Heights", "Fields"],
        DistrictKind::Industry => &["Works", "Docks", "Yards"],
        DistrictKind::Suburb => &["Meadows", "Vale", "Hollow"],
    }
}

const KINDS: [DistrictKind; 7] = [
    DistrictKind::Centre,
    DistrictKind::Commerce,
    DistrictKind::Government,
    DistrictKind::OldTown,
    DistrictKind::Housing,
    DistrictKind::Industry,
    DistrictKind::Suburb,
];

/// All name pools of one world.
pub struct Names {
    cities: Vec<String>,
    districts: Vec<(DistrictKind, Namer)>,
    wards: Namer,
    streets: Namer,
    avenues: Namer,
    highways: usize,
}

impl Names {
    pub fn new(rng: &mut Rng) -> Self {
        let mut cities: Vec<String> = CITY_PREFIXES
            .iter()
            .flat_map(|p| CITY_SUFFIXES.iter().map(move |s| format!("{p}{s}")))
            .collect();
        rng.shuffle(&mut cities);
        let districts = KINDS
            .iter()
            .map(|&kind| (kind, Namer::new(rng, DISTRICT_PREFIXES, district_suffixes(kind))))
            .collect();
        Self {
            cities,
            districts,
            wards: Namer::new(rng, WARD_PREFIXES, WARD_SUFFIXES),
            streets: Namer::new(rng, STREET_PREFIXES, STREET_SUFFIXES),
            avenues: Namer::new(rng, AVENUE_PREFIXES, AVENUE_SUFFIXES),
            highways: 0,
        }
    }

    pub fn city(&mut self) -> String {
        self.cities.pop().expect("city names exhausted")
    }

    pub fn district(&mut self, kind: DistrictKind) -> String {
        let (_, namer) = self.districts.iter_mut().find(|(k, _)| *k == kind).expect("every kind has a pool");
        namer.take()
    }

    pub fn ward(&mut self) -> String {
        self.wards.take()
    }

    pub fn street(&mut self) -> String {
        self.streets.take()
    }

    pub fn avenue(&mut self) -> String {
        self.avenues.take()
    }

    pub fn highway(&mut self) -> String {
        let name = HIGHWAY_NAMES.get(self.highways).expect("highway names exhausted: add more");
        self.highways += 1;
        (*name).to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn names_do_not_repeat_until_the_pool_is_empty() {
        let mut names = Names::new(&mut Rng::new(1));
        let all: Vec<String> = (0..WARD_PREFIXES.len() * WARD_SUFFIXES.len()).map(|_| names.ward()).collect();
        assert_eq!(all.iter().collect::<HashSet<_>>().len(), all.len());
    }

    #[test]
    fn pools_are_disjoint() {
        let mut names = Names::new(&mut Rng::new(2));
        let mut mixed = vec![names.city(), names.ward(), names.street(), names.avenue(), names.highway()];
        mixed.extend(KINDS.iter().map(|&k| names.district(k)));
        assert_eq!(mixed.iter().collect::<HashSet<_>>().len(), mixed.len());
    }

    #[test]
    fn district_names_say_what_the_district_is() {
        let mut names = Names::new(&mut Rng::new(3));
        let name = names.district(DistrictKind::Industry);
        assert!(["Works", "Docks", "Yards"].iter().any(|s| name.ends_with(s)), "{name}");
    }

    #[test]
    fn district_suffixes_are_unique_across_kinds() {
        let all: Vec<&str> = KINDS.iter().flat_map(|&k| district_suffixes(k).iter().copied()).collect();
        assert_eq!(all.iter().collect::<HashSet<_>>().len(), all.len());
    }
}
