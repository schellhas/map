//! The maps the player made: a folder with one file per map (in the format of `world::format`).
//! The name of a map is the name of its file. Writing is safe: a map is written to a temporary
//! file first, so a failure never leaves half a map behind.

use crate::world::format::{self, FormatError};
use crate::world::World;
use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

const EXTENSION: &str = "map";
const TEMPORARY_EXTENSION: &str = "map.tmp";
pub const MAX_NAME_CHARS: usize = 40;

#[derive(Debug)]
pub enum StoreError {
    /// The name cannot be used; the text says why.
    BadName(&'static str),
    /// A map of that name is there already.
    Exists,
    NotFound,
    Io(io::Error),
    Format(FormatError),
}

impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BadName(why) => write!(f, "{why}"),
            Self::Exists => write!(f, "a map with this name exists already"),
            Self::NotFound => write!(f, "there is no such map"),
            Self::Io(e) => write!(f, "{e}"),
            Self::Format(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for StoreError {}

impl From<io::Error> for StoreError {
    fn from(e: io::Error) -> Self {
        if e.kind() == io::ErrorKind::NotFound { Self::NotFound } else { Self::Io(e) }
    }
}

/// A map in the folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MapInfo {
    pub name: String,
    pub modified: Option<SystemTime>,
}

/// The name without the spaces round it, if it can be the name of a map: not empty, not too long,
/// and made of letters, digits, spaces and `- _ . ( )`, so it is safe as a file name everywhere.
pub fn valid_name(name: &str) -> Result<String, StoreError> {
    let name = name.trim();
    if name.is_empty() {
        return Err(StoreError::BadName("the name is empty"));
    }
    if name.chars().count() > MAX_NAME_CHARS {
        return Err(StoreError::BadName("the name is too long"));
    }
    if name.starts_with('.') {
        return Err(StoreError::BadName("the name must not start with a dot"));
    }
    if !name.chars().all(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_' | '.' | '(' | ')')) {
        return Err(StoreError::BadName("only letters, digits, spaces and - _ . ( ) are allowed"));
    }
    Ok(name.to_string())
}

/// Whether the character may be typed into a name.
pub fn is_name_char(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, ' ' | '-' | '_' | '.' | '(' | ')')
}

pub struct MapStore {
    folder: PathBuf,
}

impl MapStore {
    pub fn new(folder: PathBuf) -> Self {
        Self { folder }
    }

    /// The folder of the maps: in the user's data folder.
    pub fn default_folder() -> Option<PathBuf> {
        let data = std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).filter(|p| p.is_absolute()).or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local").join("share")))?;
        Some(data.join("oberbefehlshaber").join("maps"))
    }

    fn path(&self, name: &str) -> PathBuf {
        self.folder.join(format!("{name}.{EXTENSION}"))
    }

    /// All maps, by name (not caring about upper and lower case). An unreadable folder has none.
    pub fn list(&self) -> Vec<MapInfo> {
        let Ok(entries) = fs::read_dir(&self.folder) else { return Vec::new() };
        let mut maps: Vec<MapInfo> = entries
            .filter_map(Result::ok)
            .filter_map(|e| {
                let path = e.path();
                let name = path.file_stem()?.to_str()?.to_string();
                (path.extension()?.to_str()? == EXTENSION && valid_name(&name).is_ok()).then(|| MapInfo { name, modified: e.metadata().and_then(|m| m.modified()).ok() })
            })
            .collect();
        maps.sort_by_key(|m| m.name.to_lowercase());
        maps
    }

    /// Whether a map has this name, not caring about upper and lower case.
    pub fn exists(&self, name: &str) -> bool {
        let wanted = name.trim().to_lowercase();
        self.list().iter().any(|m| m.name.to_lowercase() == wanted)
    }

    /// The real name of the map that is called this, not caring about upper and lower case.
    fn found(&self, name: &str) -> Option<String> {
        let wanted = name.trim().to_lowercase();
        self.list().into_iter().find(|m| m.name.to_lowercase() == wanted).map(|m| m.name)
    }

    /// Saves a map. A map of the same name is only replaced if `replace` is true.
    pub fn save(&self, name: &str, world: &World, replace: bool) -> Result<String, StoreError> {
        let name = valid_name(name)?;
        let existing = self.found(&name);
        if existing.is_some() && !replace {
            return Err(StoreError::Exists);
        }
        let name = existing.unwrap_or(name);
        fs::create_dir_all(&self.folder)?;
        let temporary = self.folder.join(format!("{name}.{TEMPORARY_EXTENSION}"));
        fs::write(&temporary, format::write(world))?;
        fs::rename(&temporary, self.path(&name))?;
        Ok(name)
    }

    pub fn load(&self, name: &str) -> Result<World, StoreError> {
        let name = self.found(name).ok_or(StoreError::NotFound)?;
        format::read(&fs::read_to_string(self.path(&name))?).map_err(StoreError::Format)
    }

    pub fn delete(&self, name: &str) -> Result<(), StoreError> {
        let name = self.found(name).ok_or(StoreError::NotFound)?;
        Ok(fs::remove_file(self.path(&name))?)
    }

    /// Gives a map another name. It fails if another map has that name already (a change of
    /// upper and lower case of the same map is fine). Returns the new name.
    pub fn rename(&self, from: &str, to: &str) -> Result<String, StoreError> {
        let from = self.found(from).ok_or(StoreError::NotFound)?;
        let to = valid_name(to)?;
        if to.to_lowercase() != from.to_lowercase() && self.exists(&to) {
            return Err(StoreError::Exists);
        }
        fs::rename(self.path(&from), self.path(&to))?;
        Ok(to)
    }

    /// A name that is free: `base`, or else `base 2`, `base 3` ...
    pub fn free_name(&self, base: &str) -> String {
        let base = valid_name(base).unwrap_or_else(|_| "New map".to_string());
        if !self.exists(&base) {
            return base;
        }
        (2..).map(|n| format!("{base} {n}")).find(|candidate| !self.exists(candidate)).expect("some number is free")
    }

    pub fn folder(&self) -> &Path {
        &self.folder
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geom::Bounds;

    /// A store in a folder of its own, removed when the test is over.
    struct Temp(PathBuf);

    impl Temp {
        fn new(name: &str) -> (Self, MapStore) {
            let folder = std::env::temp_dir().join(format!("oberbefehlshaber-store-{}-{name}", std::process::id()));
            let _ = fs::remove_dir_all(&folder);
            (Self(folder.clone()), MapStore::new(folder.join("maps")))
        }
    }

    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn world(width: f32) -> World {
        World::new(Bounds::new(0.0, 0.0, width, 100.0))
    }

    #[test]
    fn names_are_checked() {
        assert_eq!(valid_name("  Old Town 2  ").unwrap(), "Old Town 2");
        for bad in ["", "   ", "../etc", "a/b", "a\\b", ".hidden", "tab\there", &"x".repeat(MAX_NAME_CHARS + 1), "star*", "new\nline"] {
            assert!(valid_name(bad).is_err(), "{bad:?}");
        }
        assert!(valid_name("Straße (alt)").is_ok(), "letters of any language");
        assert!(valid_name(&"x".repeat(MAX_NAME_CHARS)).is_ok());
        assert!(is_name_char('a') && is_name_char(' ') && !is_name_char('/') && !is_name_char('\n'));
    }

    #[test]
    fn a_saved_map_comes_back_and_is_listed() {
        let (_temp, store) = Temp::new("save");
        assert!(store.list().is_empty(), "no folder yet: no maps");
        assert_eq!(store.save("My map", &world(500.0), false).unwrap(), "My map");
        assert_eq!(store.load("My map").unwrap(), world(500.0));
        let list = store.list();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].name, "My map");
        assert!(list[0].modified.is_some());
    }

    #[test]
    fn maps_are_listed_by_name_without_caring_about_case() {
        let (_temp, store) = Temp::new("order");
        for name in ["banana", "Apple", "cherry", "Banana split"] {
            store.save(name, &world(1.0), false).unwrap();
        }
        let names: Vec<_> = store.list().into_iter().map(|m| m.name).collect();
        assert_eq!(names, ["Apple", "banana", "Banana split", "cherry"]);
    }

    #[test]
    fn a_map_is_not_overwritten_unless_that_is_asked_for() {
        let (_temp, store) = Temp::new("overwrite");
        store.save("Town", &world(1.0), false).unwrap();
        assert!(matches!(store.save("Town", &world(2.0), false), Err(StoreError::Exists)));
        assert!(matches!(store.save("town", &world(2.0), false), Err(StoreError::Exists)), "case does not make a new name");
        assert_eq!(store.load("Town").unwrap(), world(1.0), "the first map is still there");
        assert_eq!(store.save("town", &world(2.0), true).unwrap(), "Town", "the existing name is kept");
        assert_eq!(store.load("Town").unwrap(), world(2.0));
        assert_eq!(store.list().len(), 1);
    }

    #[test]
    fn saving_leaves_no_temporary_file() {
        let (_temp, store) = Temp::new("temporary");
        store.save("A", &world(1.0), false).unwrap();
        let files: Vec<_> = fs::read_dir(store.folder()).unwrap().filter_map(Result::ok).map(|e| e.file_name().to_string_lossy().to_string()).collect();
        assert_eq!(files, ["A.map"]);
    }

    #[test]
    fn a_map_can_be_deleted() {
        let (_temp, store) = Temp::new("delete");
        store.save("Gone", &world(1.0), false).unwrap();
        store.delete("gone").unwrap();
        assert!(store.list().is_empty() && !store.exists("Gone"));
        assert!(matches!(store.delete("Gone"), Err(StoreError::NotFound)));
        assert!(matches!(store.load("Gone"), Err(StoreError::NotFound)));
    }

    #[test]
    fn a_map_can_be_renamed_but_not_onto_another() {
        let (_temp, store) = Temp::new("rename");
        store.save("One", &world(1.0), false).unwrap();
        store.save("Two", &world(2.0), false).unwrap();
        assert!(matches!(store.rename("One", "two"), Err(StoreError::Exists)));
        assert!(matches!(store.rename("One", "bad/name"), Err(StoreError::BadName(_))));
        assert!(matches!(store.rename("Nine", "Ten"), Err(StoreError::NotFound)));
        assert_eq!(store.rename("One", "Uno").unwrap(), "Uno");
        assert_eq!(store.load("Uno").unwrap(), world(1.0));
        assert!(!store.exists("One"));
        assert_eq!(store.rename("Uno", "UNO").unwrap(), "UNO", "only the case changes");
        assert_eq!(store.list().len(), 2);
    }

    #[test]
    fn a_free_name_is_found() {
        let (_temp, store) = Temp::new("free");
        assert_eq!(store.free_name("New map"), "New map");
        store.save("New map", &world(1.0), false).unwrap();
        store.save("New map 2", &world(1.0), false).unwrap();
        assert_eq!(store.free_name("New map"), "New map 3");
        assert_eq!(store.free_name("???"), "New map 3", "a bad base becomes the standard name");
    }

    #[test]
    fn a_broken_file_is_an_error_and_other_files_are_ignored() {
        let (_temp, store) = Temp::new("broken");
        store.save("Fine", &world(1.0), false).unwrap();
        fs::write(store.folder().join("Broken.map"), "not a map").unwrap();
        fs::write(store.folder().join("notes.txt"), "hello").unwrap();
        fs::write(store.folder().join("Half.map.tmp"), "x").unwrap();
        assert!(matches!(store.load("Broken"), Err(StoreError::Format(_))));
        let names: Vec<_> = store.list().into_iter().map(|m| m.name).collect();
        assert_eq!(names, ["Broken", "Fine"]);
    }

    #[test]
    fn the_default_folder_is_in_the_data_folder() {
        if let Some(folder) = MapStore::default_folder() {
            assert!(folder.ends_with("oberbefehlshaber/maps"));
        }
    }
}
