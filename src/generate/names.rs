//! Unique names, drawn without replacement from a shuffled pool of prefix + suffix combinations.

use crate::rng::Rng;

const CITY_PREFIXES: &[&str] = &["Bright", "Oak", "Stone", "Elder", "Kettle"];
const CITY_SUFFIXES: &[&str] = &["water", "ford", "haven", "bridge"];

const DISTRICT_PREFIXES: &[&str] = &["Old", "North", "South", "East", "West", "High", "Low", "New"];
const DISTRICT_SUFFIXES: &[&str] = &["Harbour", "Heights", "Market", "Gardens", "Quarter"];

const WARD_PREFIXES: &[&str] = &[
    "Mill", "Kettle", "Cooper", "Tanner", "Baker", "Salt", "Willow", "Alder", "Thistle", "Fennel",
    "Lark", "Heron",
];
const WARD_SUFFIXES: &[&str] = &["Row", "Fold", "Close", "Green", "Court", "Walk"];

const STREET_PREFIXES: &[&str] = &[
    "Anchor", "Bell", "Crow", "Dove", "Ember", "Flint", "Glass", "Hazel", "Iron", "Juniper",
    "Lantern", "Maple", "Nettle", "Orchard", "Pebble", "Quill", "Raven", "Sage", "Thorn", "Violet",
];
const STREET_SUFFIXES: &[&str] = &["Street", "Lane", "Road"];

const AVENUE_PREFIXES: &[&str] = &["Grand", "Royal", "Crown", "Sovereign", "Victory", "Liberty"];
const AVENUE_SUFFIXES: &[&str] = &["Avenue", "Boulevard"];

pub const RIVER_NAME: &str = "Silverrun";
pub const HIGHWAY_NAME: &str = "Trunk Road 1";

/// A pool of names that never repeats.
struct Namer(Vec<String>);

impl Namer {
    fn new(rng: &mut Rng, prefixes: &[&str], suffixes: &[&str], joiner: &str) -> Self {
        let mut pool: Vec<String> = prefixes
            .iter()
            .flat_map(|p| suffixes.iter().map(move |s| format!("{p}{joiner}{s}")))
            .collect();
        rng.shuffle(&mut pool);
        Self(pool)
    }

    fn take(&mut self) -> String {
        self.0.pop().expect("name pool exhausted: add more words")
    }
}

/// All name pools of one world.
pub struct Names {
    cities: Namer,
    districts: Namer,
    wards: Namer,
    streets: Namer,
    avenues: Namer,
}

impl Names {
    pub fn new(rng: &mut Rng) -> Self {
        Self {
            cities: Namer::new(rng, CITY_PREFIXES, CITY_SUFFIXES, ""),
            districts: Namer::new(rng, DISTRICT_PREFIXES, DISTRICT_SUFFIXES, " "),
            wards: Namer::new(rng, WARD_PREFIXES, WARD_SUFFIXES, " "),
            streets: Namer::new(rng, STREET_PREFIXES, STREET_SUFFIXES, " "),
            avenues: Namer::new(rng, AVENUE_PREFIXES, AVENUE_SUFFIXES, " "),
        }
    }

    pub fn city(&mut self) -> String {
        self.cities.take()
    }

    pub fn district(&mut self) -> String {
        self.districts.take()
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
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn names_do_not_repeat_until_the_pool_is_empty() {
        let mut names = Names::new(&mut Rng::new(1));
        let all: Vec<String> = (0..WARD_PREFIXES.len() * WARD_SUFFIXES.len())
            .map(|_| names.ward())
            .collect();
        assert_eq!(all.iter().collect::<HashSet<_>>().len(), all.len());
    }

    #[test]
    fn pools_are_disjoint() {
        let mut names = Names::new(&mut Rng::new(2));
        let mixed = [names.city(), names.district(), names.ward(), names.street(), names.avenue()];
        assert_eq!(mixed.iter().collect::<HashSet<_>>().len(), mixed.len());
    }
}
