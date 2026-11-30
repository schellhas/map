//! Command-line options. Besides the data file they make views reproducible
//! (`--view`, `--map`, `--tilt`, `--heading`, `--theme`, ...) and can render one picture without
//! opening a window (`--screenshot`).

use std::path::PathBuf;

use anyhow::{Context, Result, bail};

use crate::settings::{BuildingView, NameMode};
use crate::theme::ThemeId;

pub const USAGE: &str = "usage: game [DATA.mtiles] [--view LAT,LON,ALTITUDE_M] [--map] \
[--tilt DEGREES] [--heading DEGREES] [--negative-grid] [--theme NAME] [--names off|local|english] [--select NAME] [--find NAME] [--search TEXT] [--top-down] [--menu] \
[--screenshot FILE.png [--size WIDTHxHEIGHT]]";

/// Picture size when `--size` is not given.
const DEFAULT_SIZE: (u32, u32) = (1280, 720);

/// Render one frame to a PNG file instead of opening a window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Screenshot {
    pub path: PathBuf,
    pub width: u32,
    pub height: u32,
}

/// A camera position given on the command line.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ViewSpec {
    pub lat_deg: f64,
    pub lon_deg: f64,
    pub altitude_m: f64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Options {
    pub data: Option<PathBuf>,
    /// An explicit view; it replaces the automatic jump to the dataset.
    pub view: Option<ViewSpec>,
    pub map_mode: bool,
    pub negative_grid: bool,
    pub theme: ThemeId,
    pub names: NameMode,
    /// Start with the thing called this selected (and outlined).
    pub select: Option<String>,
    /// Fly to the best match for this name and select it.
    pub find: Option<String>,
    /// Start with the search box open and this typed into it.
    pub search: Option<String>,
    pub buildings: BuildingView,
    /// Start with the menu open.
    pub menu: bool,
    pub screenshot: Option<Screenshot>,
    pub tilt_deg: Option<f64>,
    pub heading_deg: Option<f64>,
}

fn parse_number(flag: &str, text: &str) -> Result<f64> {
    let value: f64 = text
        .trim()
        .parse()
        .with_context(|| format!("{flag}: `{text}` is not a number"))?;
    if !value.is_finite() {
        bail!("{flag}: `{text}` is not finite");
    }
    Ok(value)
}

fn parse_size(text: &str) -> Result<(u32, u32)> {
    let (width, height) = text
        .split_once('x')
        .and_then(|(w, h)| Some((w.parse::<u32>().ok()?, h.parse::<u32>().ok()?)))
        .with_context(|| format!("--size expects WIDTHxHEIGHT, got `{text}`"))?;
    if !(1..=8192).contains(&width) || !(1..=8192).contains(&height) {
        bail!("--size must be between 1x1 and 8192x8192, got `{text}`");
    }
    Ok((width, height))
}

fn parse_view(text: &str) -> Result<ViewSpec> {
    let parts: Vec<&str> = text.split(',').collect();
    let [lat, lon, altitude] = parts[..] else {
        bail!("--view expects LAT,LON,ALTITUDE_M, got `{text}`");
    };
    let spec = ViewSpec {
        lat_deg: parse_number("--view latitude", lat)?,
        lon_deg: parse_number("--view longitude", lon)?,
        altitude_m: parse_number("--view altitude", altitude)?,
    };
    if !(-90.0..=90.0).contains(&spec.lat_deg) {
        bail!(
            "--view latitude must be within -90..90, got {}",
            spec.lat_deg
        );
    }
    if spec.altitude_m <= 0.0 {
        bail!("--view altitude must be positive, got {}", spec.altitude_m);
    }
    Ok(spec)
}

impl Options {
    /// Parses the arguments after the program name.
    pub fn parse<I>(args: I) -> Result<Self>
    where
        I: IntoIterator<Item = String>,
    {
        let mut args = args.into_iter();
        let mut options = Self::default();
        let mut screenshot_size = DEFAULT_SIZE;
        while let Some(arg) = args.next() {
            let mut value =
                |flag: &str| args.next().with_context(|| format!("{flag} needs a value"));
            match arg.as_str() {
                "--view" => options.view = Some(parse_view(&value("--view")?)?),
                "--tilt" => options.tilt_deg = Some(parse_number("--tilt", &value("--tilt")?)?),
                "--heading" => {
                    options.heading_deg = Some(parse_number("--heading", &value("--heading")?)?);
                }
                "--map" => options.map_mode = true,
                "--negative-grid" => options.negative_grid = true,
                "--top-down" => options.buildings = BuildingView::TopDown,
                "--menu" => options.menu = true,
                "--theme" => {
                    let name = value("--theme")?;
                    options.theme = ThemeId::from_name(&name)
                        .with_context(|| format!("--theme: unknown theme `{name}`"))?;
                }
                "--select" => options.select = Some(value("--select")?),
                "--find" => options.find = Some(value("--find")?),
                "--search" => options.search = Some(value("--search")?),
                "--names" => {
                    options.names = match value("--names")?.as_str() {
                        "off" => NameMode::Off,
                        "local" => NameMode::Local,
                        "english" => NameMode::English,
                        other => bail!("--names expects off, local or english, got `{other}`"),
                    };
                }
                "--screenshot" => {
                    let path = PathBuf::from(value("--screenshot")?);
                    let (width, height) = screenshot_size;
                    options.screenshot = Some(Screenshot {
                        path,
                        width,
                        height,
                    });
                }
                "--size" => {
                    screenshot_size = parse_size(&value("--size")?)?;
                    if let Some(shot) = &mut options.screenshot {
                        (shot.width, shot.height) = screenshot_size;
                    }
                }
                flag if flag.starts_with("--") => bail!("unknown option `{flag}`"),
                path if options.data.is_none() => options.data = Some(PathBuf::from(path)),
                extra => bail!("unexpected argument `{extra}`"),
            }
        }
        Ok(options)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Result<Options> {
        Options::parse(args.iter().map(ToString::to_string))
    }

    #[test]
    fn no_arguments_gives_defaults() {
        assert_eq!(parse(&[]).unwrap(), Options::default());
    }

    #[test]
    fn positional_argument_is_the_data_file() {
        let options = parse(&["city.mtiles"]).unwrap();
        assert_eq!(options.data, Some(PathBuf::from("city.mtiles")));
    }

    #[test]
    fn all_flags_are_understood_in_any_order() {
        let options = parse(&[
            "--map",
            "--view",
            "53.07,8.8,500",
            "x.mtiles",
            "--tilt",
            "70",
            "--heading",
            "-20",
            "--negative-grid",
        ])
        .unwrap();
        assert!(options.map_mode && options.negative_grid);
        assert_eq!(
            options.view,
            Some(ViewSpec {
                lat_deg: 53.07,
                lon_deg: 8.8,
                altitude_m: 500.0
            })
        );
        assert_eq!(options.tilt_deg, Some(70.0));
        assert_eq!(options.heading_deg, Some(-20.0));
        assert_eq!(options.data, Some(PathBuf::from("x.mtiles")));
    }

    #[test]
    fn theme_building_and_menu_flags_are_understood() {
        let options = parse(&["--theme", "paper", "--top-down", "--menu"]).unwrap();
        assert_eq!(options.theme, ThemeId::Paper);
        assert!(options.menu);
        assert_eq!(options.buildings, BuildingView::TopDown);
        assert!(parse(&["--theme", "neon"]).is_err());
    }

    #[test]
    fn the_names_mode_is_understood() {
        assert_eq!(parse(&[]).unwrap().names, NameMode::Local);
        assert_eq!(
            parse(&["--names", "english"]).unwrap().names,
            NameMode::English
        );
        assert_eq!(parse(&["--names", "off"]).unwrap().names, NameMode::Off);
        assert!(parse(&["--names", "loud"]).is_err());
    }

    #[test]
    fn a_screenshot_takes_its_size_from_before_or_after() {
        let shot = |args: &[&str]| parse(args).unwrap().screenshot.unwrap();
        let default = shot(&["--screenshot", "a.png"]);
        assert_eq!((default.width, default.height), DEFAULT_SIZE);
        assert_eq!(default.path, PathBuf::from("a.png"));
        assert_eq!(
            shot(&["--size", "800x600", "--screenshot", "a.png"]).width,
            800
        );
        assert_eq!(
            shot(&["--screenshot", "a.png", "--size", "640x480"]).height,
            480
        );
        for bad in ["800", "0x600", "9000x10", "axb"] {
            assert!(parse(&["--size", bad]).is_err(), "{bad}");
        }
    }

    #[test]
    fn unknown_flag_is_an_error_naming_it() {
        let error = parse(&["--bogus"]).unwrap_err().to_string();
        assert!(error.contains("--bogus"), "{error}");
    }

    #[test]
    fn malformed_values_are_rejected() {
        for args in [
            &["--view", "1,2"][..],
            &["--view", "1,2,x"],
            &["--view", "95,0,100"],
            &["--view", "0,0,-5"],
            &["--tilt"],
            &["--tilt", "inf"],
            &["a.mtiles", "b.mtiles"],
        ] {
            assert!(parse(args).is_err(), "{args:?}");
        }
    }
}
