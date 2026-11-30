//! Searching the map by name: an index of the names, the search box state, ranking of the matches,
//! and how far to zoom when flying to a result.

pub mod index;
pub mod paint;

use mapdata::PlaceClass;
use mapmesh::LabelKind;

use index::{Entry, NameIndex};

/// Results shown in the box.
pub const MAX_RESULTS: usize = 8;

/// The text field and the highlighted result.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SearchBox {
    pub open: bool,
    pub query: String,
    /// Index of the highlighted result.
    pub selected: usize,
}

impl SearchBox {
    pub fn open(&mut self) {
        self.open = true;
        self.query.clear();
        self.selected = 0;
    }

    pub fn close(&mut self) {
        self.open = false;
    }

    /// Adds typed text (control characters are ignored).
    pub fn type_text(&mut self, text: &str) {
        self.query.extend(text.chars().filter(|c| !c.is_control()));
        self.selected = 0;
    }

    pub fn backspace(&mut self) {
        self.query.pop();
        self.selected = 0;
    }

    /// Moves the highlight by `delta` among `count` results, staying within them.
    pub fn move_selection(&mut self, delta: isize, count: usize) {
        let last = count.saturating_sub(1);
        self.selected = self.selected.saturating_add_signed(delta).min(last);
    }
}

/// How well `entry` matches the lower-case `query`: 0 exact, 1 prefix, 2 anywhere; `None` if not.
fn match_rank(entry: &Entry, query: &str) -> Option<u8> {
    let names = [
        Some(entry.names.local.as_str()),
        entry.names.english.as_deref(),
    ];
    names
        .into_iter()
        .flatten()
        .filter_map(|name| {
            let name = name.to_lowercase();
            if name == query {
                Some(0)
            } else if name.starts_with(query) {
                Some(1)
            } else {
                name.contains(query).then_some(2)
            }
        })
        .min()
}

impl NameIndex {
    /// The best matches for `query` (any letter case, in either language): exact before prefix before
    /// anywhere, then bigger kinds of thing, then shorter names.
    #[must_use]
    pub fn search(&self, query: &str, limit: usize) -> Vec<&Entry> {
        let query = query.trim().to_lowercase();
        if query.is_empty() {
            return Vec::new();
        }
        let mut matches: Vec<(u8, &Entry)> = self
            .entries()
            .iter()
            .filter_map(|entry| Some((match_rank(entry, &query)?, entry)))
            .collect();
        matches.sort_by(|a, b| {
            a.0.cmp(&b.0)
                .then(a.1.kind.rank().cmp(&b.1.kind.rank()))
                .then(
                    a.1.names
                        .local
                        .chars()
                        .count()
                        .cmp(&b.1.names.local.chars().count()),
                )
                .then(a.1.names.local.cmp(&b.1.names.local))
        });
        matches
            .into_iter()
            .take(limit)
            .map(|(_, entry)| entry)
            .collect()
    }
}

/// How high above the ground to look at `entry` after flying there, in metres.
#[must_use]
pub fn fly_altitude_m(entry: &Entry) -> f64 {
    const METRES_PER_DEGREE: f64 = 111_000.0;
    const MIN_M: f64 = 800.0;
    const MAX_M: f64 = 4_000_000.0;
    if entry.extent_deg > 0.0 {
        return (entry.extent_deg * METRES_PER_DEGREE * 1.1).clamp(MIN_M, MAX_M);
    }
    match entry.kind {
        LabelKind::Place(PlaceClass::Country) => 2_500_000.0,
        LabelKind::Place(PlaceClass::State) => 400_000.0,
        LabelKind::Place(PlaceClass::City) => 50_000.0,
        LabelKind::Place(PlaceClass::Town) => 20_000.0,
        LabelKind::Place(PlaceClass::Village) => 8_000.0,
        _ => 4_000.0,
    }
}

/// A short English word for the kind of `entry`, shown next to a result.
#[must_use]
pub fn kind_word(kind: LabelKind) -> &'static str {
    match kind {
        LabelKind::Place(PlaceClass::Country) => "COUNTRY",
        LabelKind::Place(PlaceClass::State) => "STATE",
        LabelKind::Place(PlaceClass::City) => "CITY",
        LabelKind::Place(PlaceClass::Town) => "TOWN",
        LabelKind::Place(PlaceClass::Village) => "VILLAGE",
        LabelKind::Place(PlaceClass::Locality) => "DISTRICT",
        LabelKind::Road(_) => "ROAD",
        LabelKind::River => "RIVER",
        LabelKind::Lake => "WATER",
        LabelKind::Park => "PARK",
        LabelKind::Boundary => "AREA",
    }
}

#[cfg(test)]
mod tests {
    use mapdata::{LonLat, Names, RoadClass};
    use mapmesh::Label;

    use super::*;

    fn label(kind: LabelKind, local: &str, english: Option<&str>, lon: f64) -> Label {
        Label {
            kind,
            names: Names {
                local: local.to_owned(),
                english: english.map(str::to_owned),
            },
            anchor: Some(LonLat { lon, lat: 0.0 }),
            along: None,
            outline: Vec::new(),
        }
    }

    fn index() -> NameIndex {
        let labels = [
            label(
                LabelKind::Place(PlaceClass::City),
                "東京",
                Some("Tokyo"),
                0.0,
            ),
            label(
                LabelKind::Place(PlaceClass::Village),
                "Tokyo Dome Village",
                None,
                10.0,
            ),
            label(
                LabelKind::Road(RoadClass::Primary),
                "Old Tokyo Road",
                None,
                20.0,
            ),
            label(
                LabelKind::Place(PlaceClass::Town),
                "Kyoto",
                Some("Kyoto"),
                30.0,
            ),
        ];
        NameIndex::from_labels(labels.iter().map(|l| (5, l)))
    }

    #[test]
    fn matching_ignores_case_and_finds_either_language() {
        let found = |q: &str| -> Vec<String> {
            index()
                .search(q, 8)
                .iter()
                .map(|e| e.names.local.clone())
                .collect()
        };
        assert_eq!(found("TOKYO")[0], "東京", "exact English match first");
        assert_eq!(found("東京"), ["東京"]);
        assert_eq!(found("zzz"), Vec::<String>::new());
        assert_eq!(found("   "), Vec::<String>::new());
    }

    #[test]
    fn exact_before_prefix_before_anywhere_and_bigger_kinds_first() {
        let index = index();
        let found: Vec<&str> = index
            .search("tokyo", 8)
            .iter()
            .map(|e| e.names.local.as_str())
            .collect();
        assert_eq!(found, ["東京", "Tokyo Dome Village", "Old Tokyo Road"]);
    }

    #[test]
    fn the_limit_applies() {
        assert_eq!(index().search("o", 2).len(), 2);
    }

    #[test]
    fn typing_and_moving_in_the_box() {
        let mut search = SearchBox::default();
        search.open();
        search.type_text("To\u{7}ky");
        search.type_text("o");
        assert_eq!(search.query, "Tokyo", "control characters are dropped");
        search.backspace();
        assert_eq!(search.query, "Toky");
        search.move_selection(1, 3);
        search.move_selection(5, 3);
        assert_eq!(search.selected, 2, "stays within the results");
        search.move_selection(-9, 3);
        assert_eq!(search.selected, 0);
        search.move_selection(1, 0);
        assert_eq!(search.selected, 0, "no results, nowhere to go");
        search.type_text("x");
        assert_eq!(search.selected, 0, "typing goes back to the first result");
        search.close();
        assert!(!search.open);
    }

    #[test]
    fn the_zoom_fits_the_size_of_the_thing() {
        let entry = |kind, extent_deg| Entry {
            kind,
            names: Names {
                local: String::new(),
                english: None,
            },
            position: LonLat { lon: 0.0, lat: 0.0 },
            extent_deg,
            outline: Vec::new(),
        };
        let city = fly_altitude_m(&entry(LabelKind::Place(PlaceClass::City), 0.0));
        let village = fly_altitude_m(&entry(LabelKind::Place(PlaceClass::Village), 0.0));
        let country = fly_altitude_m(&entry(LabelKind::Place(PlaceClass::Country), 0.0));
        assert!(village < city && city < country);
        let small = fly_altitude_m(&entry(LabelKind::Boundary, 0.05));
        let big = fly_altitude_m(&entry(LabelKind::Boundary, 3.0));
        assert!(small < big);
        assert!(
            (fly_altitude_m(&entry(LabelKind::Lake, 1e-6)) - 800.0).abs() < 1e-6,
            "never closer than the minimum"
        );
        assert!(fly_altitude_m(&entry(LabelKind::Boundary, 90.0)) <= 4_000_000.0);
    }

    #[test]
    fn every_kind_has_a_word() {
        assert_eq!(kind_word(LabelKind::Boundary), "AREA");
        assert_eq!(kind_word(LabelKind::Road(RoadClass::Path)), "ROAD");
    }
}
