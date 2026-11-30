//! Reading OSM tags: single values and the names of an element.

use crate::feature::Names;

/// The value of tag `key`.
pub(crate) fn get<'a>(tags: &[(&'a str, &'a str)], key: &str) -> Option<&'a str> {
    tags.iter().find(|(k, _)| *k == key).map(|(_, v)| *v)
}

/// The English name: `name:en`, else the international name, if it differs from `local`.
fn english_name<'a>(tags: &[(&'a str, &'a str)], local: &str) -> Option<&'a str> {
    ["name:en", "int_name"]
        .into_iter()
        .filter_map(|key| get(tags, key))
        .find(|name| !name.is_empty() && *name != local)
}

/// The names of the element: its `name`, and an English name where OSM has one. `None` if it
/// has no (or an empty) `name`.
#[must_use]
pub fn names_of(tags: &[(&str, &str)]) -> Option<Names> {
    let local = get(tags, "name").filter(|name| !name.is_empty())?;
    Some(Names {
        local: local.to_owned(),
        english: english_name(tags, local).map(str::to_owned),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_needs_to_be_present_and_not_empty() {
        assert_eq!(names_of(&[("highway", "primary")]), None);
        assert_eq!(names_of(&[("name", "")]), None);
        assert_eq!(names_of(&[("name", "A")]).unwrap().local, "A");
    }

    #[test]
    fn the_english_name_falls_back_to_the_international_name_and_skips_duplicates() {
        let english = |tags: &[(&str, &str)]| names_of(tags).unwrap().english;
        assert_eq!(
            english(&[("name", "München"), ("int_name", "Munich")]),
            Some("Munich".to_owned())
        );
        assert_eq!(english(&[("name", "Bremen"), ("name:en", "Bremen")]), None);
        assert_eq!(
            english(&[("name", "A"), ("name:en", "B"), ("int_name", "C")]),
            Some("B".to_owned())
        );
    }
}
