//! The player's settings and the small text file they are kept in. Pure code apart from the two
//! functions that read and write the file.
//!
//! The file has one `key = value` per line:
//!
//! ```text
//! font = mono
//! fullscreen = off
//! resolution = 1280x800
//! fps_limit = 60
//! fps_unlimited = off
//! show_fps = on
//! ```

use std::fmt;
use std::io;
use std::path::{Path, PathBuf};

/// The two fonts of the game.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FontChoice {
    /// The built-in 5 x 7 pixel font.
    Pixel,
    /// DejaVu Sans Mono, a vector font.
    Mono,
}

impl FontChoice {
    pub const ALL: [FontChoice; 2] = [Self::Pixel, Self::Mono];

    /// What the player reads.
    pub fn label(self) -> &'static str {
        match self {
            Self::Pixel => "Pixel",
            Self::Mono => "DejaVu Sans Mono",
        }
    }

    /// What the file says.
    fn key(self) -> &'static str {
        match self {
            Self::Pixel => "pixel",
            Self::Mono => "mono",
        }
    }
}

/// The window sizes that the settings offer, in pixels.
pub const RESOLUTIONS: [(u32, u32); 6] = [(1024, 640), (1280, 720), (1280, 800), (1600, 900), (1920, 1080), (2560, 1440)];
/// The frame rate limit goes from `FPS_CAP_MIN` to `FPS_CAP_MAX` in steps of `FPS_CAP_STEP`.
pub const FPS_CAP_MIN: u32 = 30;
pub const FPS_CAP_MAX: u32 = 360;
pub const FPS_CAP_STEP: u32 = 10;

/// Resolutions in a file must be at least this big and at most this big.
const MIN_RESOLUTION: (u32, u32) = (640, 400);
const MAX_RESOLUTION: (u32, u32) = (7680, 4320);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Settings {
    pub font: FontChoice,
    pub fullscreen: bool,
    /// The size of the window when it is not full screen.
    pub resolution: (u32, u32),
    /// The frame rate limit. It is kept when the limit is switched off, so that switching it on
    /// again brings back the number.
    pub fps_cap: u32,
    pub fps_unlimited: bool,
    pub show_fps: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self { font: FontChoice::Pixel, fullscreen: false, resolution: (1280, 800), fps_cap: 60, fps_unlimited: true, show_fps: true }
    }
}

impl Settings {
    /// The frame rate to hold, or `None` for no limit.
    pub fn fps_limit(&self) -> Option<u32> {
        (!self.fps_unlimited).then_some(self.fps_cap)
    }

    /// Sets the frame rate limit; it is brought onto the scale of the slider.
    pub fn set_fps_cap(&mut self, cap: u32) {
        let stepped = (cap.clamp(FPS_CAP_MIN, FPS_CAP_MAX) - FPS_CAP_MIN + FPS_CAP_STEP / 2) / FPS_CAP_STEP * FPS_CAP_STEP + FPS_CAP_MIN;
        self.fps_cap = stepped.min(FPS_CAP_MAX);
    }

    /// The settings as the text of the settings file.
    pub fn to_text(&self) -> String {
        format!(
            "font = {}\nfullscreen = {}\nresolution = {}x{}\nfps_limit = {}\nfps_unlimited = {}\nshow_fps = {}\n",
            self.font.key(),
            on_off(self.fullscreen),
            self.resolution.0,
            self.resolution.1,
            self.fps_cap,
            on_off(self.fps_unlimited),
            on_off(self.show_fps),
        )
    }

    /// Reads the text of a settings file. A line that is unknown or wrong is ignored, and what is
    /// not in the file keeps its default, so an old or hand-edited file never stops the game.
    pub fn from_text(text: &str) -> Self {
        let mut settings = Self::default();
        for line in text.lines() {
            let Some((key, value)) = line.split_once('=') else { continue };
            let value = value.trim();
            match key.trim() {
                "font" => settings.font = FontChoice::ALL.into_iter().find(|f| f.key() == value).unwrap_or(settings.font),
                "fullscreen" => settings.fullscreen = parse_on_off(value).unwrap_or(settings.fullscreen),
                "resolution" => settings.resolution = parse_resolution(value).unwrap_or(settings.resolution),
                "fps_limit" => match value {
                    // Older files said "unlimited" here.
                    "unlimited" => settings.fps_unlimited = true,
                    _ => value.parse().iter().for_each(|&cap| settings.set_fps_cap(cap)),
                },
                "fps_unlimited" => settings.fps_unlimited = parse_on_off(value).unwrap_or(settings.fps_unlimited),
                "show_fps" => settings.show_fps = parse_on_off(value).unwrap_or(settings.show_fps),
                _ => {}
            }
        }
        settings
    }
}

fn on_off(value: bool) -> &'static str {
    if value { "on" } else { "off" }
}

fn parse_on_off(value: &str) -> Option<bool> {
    match value {
        "on" => Some(true),
        "off" => Some(false),
        _ => None,
    }
}

fn parse_resolution(value: &str) -> Option<(u32, u32)> {
    let (w, h) = value.split_once('x')?;
    let (w, h) = (w.trim().parse::<u32>().ok()?, h.trim().parse::<u32>().ok()?);
    ((MIN_RESOLUTION.0..=MAX_RESOLUTION.0).contains(&w) && (MIN_RESOLUTION.1..=MAX_RESOLUTION.1).contains(&h)).then_some((w, h))
}

/// How a settings file can fail to be read or written.
#[derive(Debug)]
pub struct FileError(io::Error);

impl fmt::Display for FileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "settings file: {}", self.0)
    }
}

impl std::error::Error for FileError {}

/// Where the settings file lives: in the user's configuration folder.
pub fn default_path() -> Option<PathBuf> {
    let config = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).filter(|p| p.is_absolute()).or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))?;
    Some(config.join("oberbefehlshaber").join("settings.txt"))
}

/// The settings in the file; the defaults if there is no file or it cannot be read.
pub fn load(path: &Path) -> Settings {
    std::fs::read_to_string(path).map(|text| Settings::from_text(&text)).unwrap_or_default()
}

/// Writes the settings file, and the folder it is in if needed.
pub fn save(settings: &Settings, path: &Path) -> Result<(), FileError> {
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder).map_err(FileError)?;
    }
    std::fs::write(path, settings.to_text()).map_err(FileError)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_file(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("oberbefehlshaber-test-{}-{name}", std::process::id()));
        folder.join("nested").join("settings.txt")
    }

    #[test]
    fn the_defaults_are_the_pixel_font_windowed_unlimited_with_the_frame_rate_shown() {
        let s = Settings::default();
        assert_eq!((s.font, s.fullscreen, s.fps_limit(), s.show_fps), (FontChoice::Pixel, false, None, true));
        assert!(RESOLUTIONS.contains(&s.resolution));
    }

    #[test]
    fn settings_survive_a_round_trip_through_text() {
        for font in FontChoice::ALL {
            for fps_unlimited in [false, true] {
                for fullscreen in [false, true] {
                    let s = Settings { font, fullscreen, resolution: (1600, 900), fps_cap: 140, fps_unlimited, show_fps: !fullscreen };
                    assert_eq!(Settings::from_text(&s.to_text()), s);
                }
            }
        }
    }

    #[test]
    fn the_file_is_readable_text() {
        let s = Settings { font: FontChoice::Mono, fullscreen: true, resolution: (1920, 1080), fps_cap: 60, fps_unlimited: false, show_fps: false };
        assert_eq!(s.to_text(), "font = mono\nfullscreen = on\nresolution = 1920x1080\nfps_limit = 60\nfps_unlimited = off\nshow_fps = off\n");
    }

    #[test]
    fn the_limit_is_the_cap_unless_it_is_switched_off_and_the_cap_is_kept() {
        let mut s = Settings { fps_cap: 120, fps_unlimited: false, ..Settings::default() };
        assert_eq!(s.fps_limit(), Some(120));
        s.fps_unlimited = true;
        assert_eq!(s.fps_limit(), None);
        assert_eq!(s.fps_cap, 120);
        s.fps_unlimited = false;
        assert_eq!(s.fps_limit(), Some(120));
    }

    #[test]
    fn the_cap_is_kept_on_the_scale_of_the_slider() {
        let mut s = Settings::default();
        for (asked, got) in [(0, FPS_CAP_MIN), (5000, FPS_CAP_MAX), (64, 60), (65, 70), (144, 140), (360, 360), (30, 30)] {
            s.set_fps_cap(asked);
            assert_eq!(s.fps_cap, got, "asked for {asked}");
            assert_eq!((s.fps_cap - FPS_CAP_MIN) % FPS_CAP_STEP, 0);
        }
    }

    #[test]
    fn wrong_lines_are_ignored_and_missing_ones_keep_their_defaults() {
        let text = "font = comic sans\nfullscreen = maybe\nresolution = 10x10\nfps_limit = lots\nshow_fps = off\nnonsense\nunknown = 1\n";
        assert_eq!(Settings::from_text(text), Settings { show_fps: false, ..Settings::default() });
        assert_eq!(Settings::from_text(""), Settings::default());
    }

    #[test]
    fn odd_but_sane_values_are_accepted_and_old_files_still_work() {
        let s = Settings::from_text("resolution = 1366 x 768\nfps_limit = 75\nfps_unlimited = off\n  font=mono  \n");
        assert_eq!((s.resolution, s.fps_limit(), s.font), ((1366, 768), Some(80), FontChoice::Mono));
        assert_eq!(Settings::from_text("resolution = 99999x768").resolution, Settings::default().resolution);
        let old = Settings::from_text("fps_limit = unlimited\n");
        assert!(old.fps_unlimited);
        assert!(!Settings::from_text("fps_limit = 90\nfps_unlimited = off\n").fps_unlimited);
    }

    #[test]
    fn the_file_is_saved_in_a_new_folder_and_loaded_again() {
        let path = temp_file("save");
        let s = Settings { font: FontChoice::Mono, fullscreen: true, resolution: (1280, 720), fps_cap: 140, fps_unlimited: false, show_fps: false };
        save(&s, &path).expect("saved");
        assert_eq!(load(&path), s);
        std::fs::remove_dir_all(path.parent().and_then(Path::parent).unwrap()).unwrap();
    }

    #[test]
    fn a_missing_file_gives_the_defaults() {
        assert_eq!(load(&temp_file("missing")), Settings::default());
    }

    #[test]
    fn the_file_lives_in_the_config_folder() {
        if let Some(path) = default_path() {
            assert!(path.ends_with("oberbefehlshaber/settings.txt"));
        }
    }
}
