//! What a click on a name selects, and which outlines belong to it.
//!
//! A road or river stands for every piece of that name (one street is many OSM ways); a place
//! stands for the administrative boundary of the same name (Shibuya, Tokyo); a lake or park for
//! the areas of that name.

use mapdata::{LonLat, Names};
use mapmesh::{Label, LabelKind};

/// The selected thing: its kind and names.
#[derive(Clone, Debug, PartialEq)]
pub struct Selection {
    pub kind: LabelKind,
    pub names: Names,
}

/// Roads of every class are one group: a street changes class along its length.
fn same_group(a: LabelKind, b: LabelKind) -> bool {
    match (a, b) {
        (LabelKind::Road(_), LabelKind::Road(_)) | (LabelKind::Place(_), LabelKind::Place(_)) => {
            true
        }
        _ => a == b,
    }
}

impl Selection {
    #[must_use]
    pub fn of(label: &Label) -> Self {
        Self {
            kind: label.kind,
            names: label.names.clone(),
        }
    }

    /// Whether `other` selects the same thing as this selection.
    #[must_use]
    pub fn same_as(&self, other: &Selection) -> bool {
        same_group(self.kind, other.kind) && self.names == other.names
    }

    /// Whether `label` is the selected label itself (same kind and names).
    #[must_use]
    pub fn is(&self, label: &Label) -> bool {
        same_group(self.kind, label.kind) && self.names == label.names
    }

    /// The kind of labels whose outlines are drawn for this selection.
    fn target(&self, other: LabelKind) -> bool {
        match self.kind {
            LabelKind::Place(_) => other == LabelKind::Boundary,
            kind => same_group(kind, other),
        }
    }

    fn matches_local(&self, other: &Label) -> bool {
        self.target(other.kind) && other.names.local == self.names.local
    }

    fn matches_english(&self, other: &Label) -> bool {
        let english = |names: &Names| names.english.clone().unwrap_or_else(|| names.local.clone());
        self.target(other.kind) && english(&other.names) == english(&self.names)
    }

    /// The outlines of everything that belongs to this selection among `labels`. Things are
    /// matched by their local name; only if there is none, by their English name.
    pub fn outlines(&self, labels: &[&Label]) -> Vec<Vec<LonLat>> {
        let collect = |matches: &dyn Fn(&Label) -> bool| -> Vec<Vec<LonLat>> {
            labels
                .iter()
                .filter(|label| matches(label))
                .flat_map(|label| label.outline.iter().cloned())
                .collect()
        };
        let by_local = collect(&|label| self.matches_local(label));
        if by_local.is_empty() {
            collect(&|label| self.matches_english(label))
        } else {
            by_local
        }
    }
}

/// Everything that is selected at the moment.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SelectionSet {
    items: Vec<Selection>,
}

impl SelectionSet {
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn clear(&mut self) {
        self.items.clear();
    }

    /// Makes `selection` the only selected thing.
    pub fn replace(&mut self, selection: Selection) {
        self.items.clear();
        self.items.push(selection);
    }

    /// Adds `selection` unless the same thing is selected already.
    pub fn add(&mut self, selection: Selection) {
        if !self.items.iter().any(|item| item.same_as(&selection)) {
            self.items.push(selection);
        }
    }

    /// Adds `selection`, or removes it if it is selected already.
    pub fn toggle(&mut self, selection: Selection) {
        let before = self.items.len();
        self.items.retain(|item| !item.same_as(&selection));
        if self.items.len() == before {
            self.items.push(selection);
        }
    }

    /// Whether `label` belongs to something selected.
    #[must_use]
    pub fn contains(&self, label: &Label) -> bool {
        self.items.iter().any(|item| item.is(label))
    }

    /// The outlines of everything selected among `labels`.
    #[must_use]
    pub fn outlines(&self, labels: &[&Label]) -> Vec<Vec<LonLat>> {
        self.items
            .iter()
            .flat_map(|item| item.outlines(labels))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use mapdata::{PlaceClass, RoadClass};

    use super::*;

    fn label(kind: LabelKind, local: &str, english: Option<&str>) -> Label {
        let at = |lon| LonLat { lon, lat: 0.0 };
        Label {
            kind,
            names: Names {
                local: local.to_owned(),
                english: english.map(str::to_owned),
            },
            anchor: Some(at(0.0)),
            along: None,
            outline: vec![vec![at(1.0), at(2.0)]],
        }
    }

    fn all(labels: &[Label]) -> Vec<&Label> {
        labels.iter().collect()
    }

    #[test]
    fn a_street_selects_every_piece_of_its_name_whatever_the_class() {
        let street = Selection::of(&label(LabelKind::Road(RoadClass::Primary), "Meiji", None));
        let labels = [
            label(LabelKind::Road(RoadClass::Primary), "Meiji", None),
            label(LabelKind::Road(RoadClass::Secondary), "Meiji", None),
            label(LabelKind::Road(RoadClass::Primary), "Other", None),
            label(LabelKind::River, "Meiji", None),
        ];
        assert_eq!(street.outlines(&all(&labels)).len(), 2);
    }

    #[test]
    fn a_place_selects_the_boundary_of_the_same_name_only() {
        let tokyo = Selection::of(&label(
            LabelKind::Place(PlaceClass::City),
            "東京",
            Some("Tokyo"),
        ));
        let labels = [
            label(LabelKind::Boundary, "東京", None),
            label(LabelKind::Boundary, "渋谷区", None),
            label(LabelKind::Place(PlaceClass::City), "東京", Some("Tokyo")),
            label(LabelKind::Park, "東京", None),
        ];
        assert_eq!(tokyo.outlines(&all(&labels)).len(), 1);
    }

    #[test]
    fn the_english_name_is_the_fallback_when_no_local_name_matches() {
        let tokyo = Selection::of(&label(
            LabelKind::Place(PlaceClass::City),
            "東京",
            Some("Tokyo"),
        ));
        let labels = [
            label(LabelKind::Boundary, "東京都", Some("Tokyo")),
            label(LabelKind::Boundary, "大阪府", Some("Osaka")),
        ];
        assert_eq!(tokyo.outlines(&all(&labels)).len(), 1);
        let local_wins = [
            label(LabelKind::Boundary, "東京", None),
            label(LabelKind::Boundary, "東京都", Some("Tokyo")),
        ];
        assert_eq!(
            tokyo.outlines(&all(&local_wins)).len(),
            1,
            "the exact local name wins"
        );
    }

    #[test]
    fn nothing_matches_means_no_outline() {
        let lake = Selection::of(&label(LabelKind::Lake, "Biwa", None));
        assert_eq!(
            lake.outlines(&all(&[label(LabelKind::Park, "Biwa", None)])),
            Vec::<Vec<LonLat>>::new()
        );
        assert_eq!(lake.outlines(&[]), Vec::<Vec<LonLat>>::new());
    }

    #[test]
    fn the_selected_label_is_recognised_again() {
        let road = label(LabelKind::Road(RoadClass::Primary), "Meiji", None);
        let selection = Selection::of(&road);
        assert!(selection.is(&road));
        assert!(selection.is(&label(LabelKind::Road(RoadClass::Tertiary), "Meiji", None)));
        assert!(!selection.is(&label(LabelKind::Road(RoadClass::Primary), "Other", None)));
        assert!(!selection.is(&label(LabelKind::River, "Meiji", None)));
    }

    #[test]
    fn a_set_adds_toggles_and_replaces() {
        let road =
            |name: &str| Selection::of(&label(LabelKind::Road(RoadClass::Primary), name, None));
        let mut set = SelectionSet::default();
        assert!(set.is_empty());
        set.add(road("A"));
        set.add(road("A"));
        set.add(road("B"));
        assert_eq!(set.len(), 2, "the same thing is not added twice");
        set.toggle(road("A"));
        assert_eq!(set.len(), 1, "toggling a selected thing removes it");
        set.toggle(road("C"));
        assert_eq!(set.len(), 2);
        set.replace(road("D"));
        assert_eq!(set.len(), 1);
        assert!(set.contains(&label(LabelKind::Road(RoadClass::Tertiary), "D", None)));
        assert!(!set.contains(&label(LabelKind::Road(RoadClass::Tertiary), "A", None)));
        set.clear();
        assert!(set.is_empty());
    }

    #[test]
    fn the_outlines_of_a_set_are_the_outlines_of_all_its_things() {
        let mut set = SelectionSet::default();
        set.add(Selection::of(&label(
            LabelKind::Road(RoadClass::Primary),
            "A",
            None,
        )));
        set.add(Selection::of(&label(LabelKind::River, "B", None)));
        let labels = [
            label(LabelKind::Road(RoadClass::Primary), "A", None),
            label(LabelKind::River, "B", None),
            label(LabelKind::River, "C", None),
        ];
        assert_eq!(set.outlines(&all(&labels)).len(), 2);
    }
}
