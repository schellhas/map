//! The map file: a world as plain text, one object per line, fields separated by tabs. It is the
//! format of saved games.
//!
//! ```text
//! light-map<TAB>2
//! bounds<TAB>x<TAB>y<TAB>width<TAB>height
//! building<TAB>id<TAB>ward<TAB>r,x,y,length,depth,angle<TAB>...
//! road<TAB>id<TAB>name<TAB>class<TAB>...<TAB>x,y;x,y;...
//! ```

use super::{
    BankKind, Building, City, District, DistrictKind, Footprint, Green, GreenKind, Id, Junction, Lake, Rail, RailKind, River, Road,
    RoadClass, Station, StationKind, Surface, Usage, Ward, World,
};
use crate::geom::{Bounds, Point, Polygon, Rect};
use std::fmt::{self, Display, Write as _};
use std::str::FromStr;

const MAGIC: &str = "light-map";
const VERSION: &str = "2";

/// A problem in a map file, with the line it was found on (1 is the first line).
#[derive(Debug, PartialEq, Eq)]
pub struct FormatError {
    pub line: usize,
    pub message: String,
}

impl Display for FormatError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "map file, line {}: {}", self.line, self.message)
    }
}

impl std::error::Error for FormatError {}

// ---- names of the enum variants in the file ----

type Table<T> = &'static [(&'static str, T)];

const ROAD_CLASSES: Table<RoadClass> =
    &[("alley", RoadClass::Alley), ("street", RoadClass::Street), ("avenue", RoadClass::Avenue), ("highway", RoadClass::Highway)];
const SURFACES: Table<Surface> = &[("dirt", Surface::Dirt), ("asphalt", Surface::Asphalt), ("cobble", Surface::Cobble)];
const RAIL_KINDS: Table<RailKind> = &[("tram", RailKind::Tram), ("regional", RailKind::Regional), ("freight", RailKind::Freight)];
const STATION_KINDS: Table<StationKind> =
    &[("halt", StationKind::Halt), ("regional", StationKind::Regional), ("terminus", StationKind::Terminus), ("freight", StationKind::Freight)];
const BANKS: Table<BankKind> = &[("natural", BankKind::Natural), ("embanked", BankKind::Embanked)];
const USAGES: Table<Usage> = &[
    ("housing", Usage::Housing),
    ("health", Usage::Health),
    ("office", Usage::Office),
    ("education", Usage::Education),
    ("commerce", Usage::Commerce),
    ("industry", Usage::Industry),
    ("culture", Usage::Culture),
    ("civic", Usage::Civic),
];
const DISTRICT_KINDS: Table<DistrictKind> = &[
    ("centre", DistrictKind::Centre),
    ("commerce", DistrictKind::Commerce),
    ("government", DistrictKind::Government),
    ("old-town", DistrictKind::OldTown),
    ("housing", DistrictKind::Housing),
    ("industry", DistrictKind::Industry),
    ("suburb", DistrictKind::Suburb),
];
const GREEN_KINDS: Table<GreenKind> = &[
    ("plain", GreenKind::Plain),
    ("meadow", GreenKind::Meadow),
    ("light-forest", GreenKind::LightForest),
    ("dense-forest", GreenKind::DenseForest),
    ("swamp", GreenKind::Swamp),
    ("farmland", GreenKind::Farmland),
    ("scrub", GreenKind::Scrub),
    ("rocky", GreenKind::Rocky),
    ("park", GreenKind::Park),
];

fn name_of<T: Copy + PartialEq>(table: Table<T>, value: T) -> &'static str {
    table.iter().find(|(_, v)| *v == value).map(|(name, _)| *name).expect("every variant is in its table")
}

fn footprint(value: &Footprint) -> String {
    match value {
        Footprint::Rectangle(rect) => format!("r,{},{},{},{},{}", num(rect.center.x), num(rect.center.y), num(rect.length), num(rect.depth), num(rect.angle)),
        Footprint::Quadrilateral(points) => format!("q;{}", points.iter().map(|&p| point(p)).collect::<Vec<_>>().join(";")),
        Footprint::Triangle(points) => format!("t;{};{};{}", point(points[0]), point(points[1]), point(points[2])),
    }
}

fn point(p: Point) -> String {
    format!("{},{}", num(p.x), num(p.y))
}

// ---- writing ----

/// The world as the text of a map file.
pub fn write(world: &World) -> String {
    let mut out = String::new();
    let mut line = |fields: &[String]| {
        out.push_str(&fields.join("\t"));
        out.push('\n');
    };
    line(&[MAGIC.into(), VERSION.into()]);
    let b = world.bounds;
    line(&["bounds".into(), num(b.min.x), num(b.min.y), num(b.width()), num(b.height())]);
    for c in &world.cities {
        line(&["city".into(), id(c.id), text(&c.name), points(&c.outline.points)]);
    }
    for d in &world.districts {
        line(&["district".into(), id(d.id), text(&d.name), name_of(DISTRICT_KINDS, d.kind).into(), id(d.city), points(&d.outline.points)]);
    }
    for w in &world.wards {
        line(&["ward".into(), id(w.id), text(&w.name), id(w.district), points(&w.outline.points)]);
    }
    for b in &world.buildings {
        line(&[
            "building".into(),
            id(b.id),
            id(b.ward),
            footprint(&b.footprint),
            num(b.floors),
            name_of(USAGES, b.usage).into(),
            num(b.capacity),
            num(b.age_years),
            num(b.condition),
            num(b.quality),
        ]);
    }
    for r in &world.roads {
        line(&[
            "road".into(),
            id(r.id),
            text(&r.name),
            name_of(ROAD_CLASSES, r.class).into(),
            num(r.lanes),
            num(r.width_m),
            num(r.speed_limit_kmh),
            flag(r.one_way),
            name_of(SURFACES, r.surface).into(),
            flag(r.sidewalks),
            flag(r.bike_lanes),
            flag(r.parking),
            num(r.condition),
            points(&r.path),
        ]);
    }
    for j in &world.junctions {
        let roads: Vec<String> = j.roads.iter().map(|&r| id(r)).collect();
        line(&["junction".into(), id(j.id), num(j.position.x), num(j.position.y), num(j.radius_m), roads.join(",")]);
    }
    for r in &world.rivers {
        line(&[
            "river".into(),
            id(r.id),
            text(&r.name),
            num(r.flow_m3s),
            num(r.depth_m),
            num(r.width_m),
            flag(r.navigable),
            name_of(BANKS, r.bank).into(),
            num(r.water_quality),
            points(&r.path),
        ]);
    }
    for l in &world.lakes {
        line(&["lake".into(), id(l.id), text(&l.name), num(l.depth_m), flag(l.navigable), num(l.water_quality), points(&l.outline.points)]);
    }
    for r in &world.rails {
        line(&[
            "rail".into(),
            id(r.id),
            name_of(RAIL_KINDS, r.kind).into(),
            num(r.tracks),
            flag(r.electrified),
            num(r.speed_limit_kmh),
            num(r.condition),
            points(&r.path),
        ]);
    }
    for s in &world.stations {
        line(&[
            "station".into(),
            id(s.id),
            text(&s.name),
            id(s.rail),
            num(s.position.x),
            num(s.position.y),
            name_of(STATION_KINDS, s.kind).into(),
            num(s.platforms),
            num(s.passengers_per_hour),
        ]);
    }
    for g in &world.greens {
        line(&[
            "green".into(),
            id(g.id),
            name_of(GREEN_KINDS, g.kind).into(),
            flag(g.buildable),
            num(g.fertility),
            num(g.wetness),
            points(&g.outline.points),
        ]);
    }
    out
}

fn num(value: impl Display) -> String {
    value.to_string()
}

fn id(id: Id) -> String {
    id.0.to_string()
}

fn flag(value: bool) -> String {
    u8::from(value).to_string()
}

/// A name never contains the characters that separate fields and lines.
fn text(value: &str) -> String {
    value.replace(['\t', '\n', '\r'], " ")
}

fn points(points: &[Point]) -> String {
    let mut out = String::new();
    for (i, p) in points.iter().enumerate() {
        if i > 0 {
            out.push(';');
        }
        let _ = write!(out, "{},{}", p.x, p.y);
    }
    out
}

// ---- reading ----

/// Reads the text of a map file.
pub fn read(source: &str) -> Result<World, FormatError> {
    let mut lines = source.lines().enumerate().map(|(i, l)| (i + 1, l));
    let (_, header) = lines.next().ok_or(FormatError { line: 1, message: "the file is empty".into() })?;
    let Some((magic, version)) = header.split_once('\t') else {
        return Err(FormatError { line: 1, message: format!("not a {MAGIC} file") });
    };
    if magic != MAGIC || !matches!(version, "1" | VERSION) {
        return Err(FormatError { line: 1, message: format!("not a supported {MAGIC} map") });
    }
    let mut world = World::default();
    for (number, line) in lines.filter(|(_, l)| !l.is_empty()) {
        let mut fields = Fields { number, parts: line.split('\t') };
        let kind = fields.next_raw()?;
        read_object(&mut world, kind, &mut fields, version)?;
        fields.finish()?;
    }
    check_sorted(&world)?;
    Ok(world)
}

fn read_object(world: &mut World, kind: &str, f: &mut Fields, version: &str) -> Result<(), FormatError> {
    match kind {
        "bounds" => world.bounds = Bounds::new(f.number()?, f.number()?, f.number()?, f.number()?),
        "city" => world.cities.push(City { id: f.id()?, name: f.text()?, outline: f.polygon()? }),
        "district" => world.districts.push(District { id: f.id()?, name: f.text()?, kind: f.choice(DISTRICT_KINDS)?, city: f.id()?, outline: f.polygon()? }),
        "ward" => world.wards.push(Ward { id: f.id()?, name: f.text()?, district: f.id()?, outline: f.polygon()? }),
        "building" => world.buildings.push(Building {
            id: f.id()?,
            ward: f.id()?,
            footprint: if version == "1" {
                Footprint::Rectangle(Rect { center: Point::new(f.number()?, f.number()?), length: f.number()?, depth: f.number()?, angle: f.number()? })
            } else {
                f.footprint()?
            },
            floors: f.number()?,
            usage: f.choice(USAGES)?,
            capacity: f.number()?,
            age_years: f.number()?,
            condition: f.number()?,
            quality: f.number()?,
        }),
        "road" => world.roads.push(Road {
            id: f.id()?,
            name: f.text()?,
            class: f.choice(ROAD_CLASSES)?,
            lanes: f.number()?,
            width_m: f.number()?,
            speed_limit_kmh: f.number()?,
            one_way: f.flag()?,
            surface: f.choice(SURFACES)?,
            sidewalks: f.flag()?,
            bike_lanes: f.flag()?,
            parking: f.flag()?,
            condition: f.number()?,
            path: f.points()?,
        }),
        "junction" => world.junctions.push(Junction {
            id: f.id()?,
            position: Point::new(f.number()?, f.number()?),
            radius_m: f.number()?,
            roads: f.ids()?,
        }),
        "river" => world.rivers.push(River {
            id: f.id()?,
            name: f.text()?,
            flow_m3s: f.number()?,
            depth_m: f.number()?,
            width_m: f.number()?,
            navigable: f.flag()?,
            bank: f.choice(BANKS)?,
            water_quality: f.number()?,
            path: f.points()?,
        }),
        "lake" => world.lakes.push(Lake {
            id: f.id()?,
            name: f.text()?,
            depth_m: f.number()?,
            navigable: f.flag()?,
            water_quality: f.number()?,
            outline: f.polygon()?,
        }),
        "rail" => world.rails.push(Rail {
            id: f.id()?,
            kind: f.choice(RAIL_KINDS)?,
            tracks: f.number()?,
            electrified: f.flag()?,
            speed_limit_kmh: f.number()?,
            condition: f.number()?,
            path: f.points()?,
        }),
        "station" => world.stations.push(Station {
            id: f.id()?,
            name: f.text()?,
            rail: f.id()?,
            position: Point::new(f.number()?, f.number()?),
            kind: f.choice(STATION_KINDS)?,
            platforms: f.number()?,
            passengers_per_hour: f.number()?,
        }),
        "green" => world.greens.push(Green {
            id: f.id()?,
            kind: f.choice(GREEN_KINDS)?,
            buildable: f.flag()?,
            fertility: f.number()?,
            wetness: f.number()?,
            outline: f.polygon()?,
        }),
        other => return Err(f.error(format!("unknown object `{other}`"))),
    }
    Ok(())
}

/// Lookups by id are binary searches, so every list must be sorted.
fn check_sorted(world: &World) -> Result<(), FormatError> {
    fn sorted<T>(items: &[T], id_of: impl Fn(&T) -> Id) -> bool {
        items.windows(2).all(|w| id_of(&w[0]) < id_of(&w[1]))
    }
    let ok = sorted(&world.cities, |o| o.id)
        && sorted(&world.districts, |o| o.id)
        && sorted(&world.wards, |o| o.id)
        && sorted(&world.buildings, |o| o.id)
        && sorted(&world.roads, |o| o.id)
        && sorted(&world.junctions, |o| o.id)
        && sorted(&world.rivers, |o| o.id)
        && sorted(&world.lakes, |o| o.id)
        && sorted(&world.rails, |o| o.id)
        && sorted(&world.stations, |o| o.id)
        && sorted(&world.greens, |o| o.id);
    if ok { Ok(()) } else { Err(FormatError { line: 0, message: "objects of one kind must have ascending ids".into() }) }
}

/// The tab-separated fields of one line, read one after another.
struct Fields<'a> {
    number: usize,
    parts: std::str::Split<'a, char>,
}

fn parse_footprint_points(raw: &str, fields: &Fields<'_>) -> Result<Vec<Point>, FormatError> {
    raw.split(';')
        .map(|pair| {
            let (x, y) = pair.split_once(',').ok_or_else(|| fields.error(format!("`{pair}` is not a point")))?;
            Ok(Point::new(
                x.parse().map_err(|_| fields.error(format!("`{x}` is not a valid number")))?,
                y.parse().map_err(|_| fields.error(format!("`{y}` is not a valid number")))?,
            ))
        })
        .collect()
}

fn parse_numbers<'a>(values: impl Iterator<Item = &'a str>, fields: &Fields<'_>) -> Result<Vec<f32>, FormatError> {
    values.map(|raw| raw.parse().map_err(|_| fields.error(format!("`{raw}` is not a valid number")))).collect()
}

impl<'a> Fields<'a> {
    fn error(&self, message: String) -> FormatError {
        FormatError { line: self.number, message }
    }

    fn next_raw(&mut self) -> Result<&'a str, FormatError> {
        self.parts.next().ok_or_else(|| self.error("too few fields".into()))
    }

    fn finish(&mut self) -> Result<(), FormatError> {
        match self.parts.next() {
            None => Ok(()),
            Some(_) => Err(self.error("too many fields".into())),
        }
    }

    fn number<T: FromStr>(&mut self) -> Result<T, FormatError> {
        let raw = self.next_raw()?;
        raw.parse().map_err(|_| self.error(format!("`{raw}` is not a valid number")))
    }

    fn footprint(&mut self) -> Result<Footprint, FormatError> {
        let raw = self.next_raw()?;
        if let Some(fields) = raw.strip_prefix("r,") {
            let values = parse_numbers(fields.split(','), self)?;
            if values.len() != 5 {
                return Err(self.error("a rectangle footprint needs five numbers".into()));
            }
            return Ok(Footprint::Rectangle(Rect {
                center: Point::new(values[0], values[1]),
                length: values[2],
                depth: values[3],
                angle: values[4],
            }));
        }
        if let Some(points) = raw.strip_prefix("q;") {
            let points = parse_footprint_points(points, self)?;
            let points: [Point; 4] = points.try_into().map_err(|_| self.error("a quadrilateral footprint needs four points".into()))?;
            return Ok(Footprint::Quadrilateral(points));
        }
        if let Some(points) = raw.strip_prefix("t;") {
            let points = parse_footprint_points(points, self)?;
            let [a, b, c]: [Point; 3] = points.try_into().map_err(|_| self.error("a triangle footprint needs three points".into()))?;
            return Ok(Footprint::Triangle([a, b, c]));
        }
        Err(self.error(format!("unknown footprint shape `{raw}`")))
    }

    fn id(&mut self) -> Result<Id, FormatError> {
        Ok(Id(self.number()?))
    }

    fn flag(&mut self) -> Result<bool, FormatError> {
        match self.next_raw()? {
            "0" => Ok(false),
            "1" => Ok(true),
            other => Err(self.error(format!("`{other}` is not 0 or 1"))),
        }
    }

    fn text(&mut self) -> Result<String, FormatError> {
        Ok(self.next_raw()?.to_string())
    }

    fn choice<T: Copy>(&mut self, table: Table<T>) -> Result<T, FormatError> {
        let raw = self.next_raw()?;
        table.iter().find(|(name, _)| *name == raw).map(|(_, v)| *v).ok_or_else(|| self.error(format!("unknown value `{raw}`")))
    }

    fn ids(&mut self) -> Result<Vec<Id>, FormatError> {
        let raw = self.next_raw()?;
        raw.split(',').filter(|s| !s.is_empty()).map(|s| s.parse().map(Id).map_err(|_| self.error(format!("`{s}` is not an id")))).collect()
    }

    fn points(&mut self) -> Result<Vec<Point>, FormatError> {
        let raw = self.next_raw()?;
        raw.split(';')
            .filter(|s| !s.is_empty())
            .map(|pair| {
                let (x, y) = pair.split_once(',').ok_or_else(|| self.error(format!("`{pair}` is not a point")))?;
                match (x.parse(), y.parse()) {
                    (Ok(x), Ok(y)) => Ok(Point::new(x, y)),
                    _ => Err(self.error(format!("`{pair}` is not a point"))),
                }
            })
            .collect()
    }

    fn polygon(&mut self) -> Result<Polygon, FormatError> {
        Ok(Polygon::new(self.points()?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_generated_world_survives_a_round_trip() {
        let world = crate::generate(7);
        let text = write(&world);
        assert_eq!(read(&text).expect("a written map can be read"), world);
    }

    #[test]
    fn triangular_buildings_survive_a_round_trip() {
        let mut world = World::new(Bounds::new(0.0, 0.0, 10.0, 10.0));
        world.buildings.push(Building {
            id: Id(1),
            ward: Id(2),
            footprint: Footprint::Triangle([Point::new(1.0, 1.0), Point::new(5.0, 1.0), Point::new(1.0, 5.0)]),
            floors: 2,
            usage: Usage::Housing,
            capacity: 1,
            age_years: 10,
            condition: 0.8,
            quality: 0.7,
        });
        world.buildings.push(Building {
            id: Id(2),
            ward: Id(2),
            footprint: Footprint::Quadrilateral([
                Point::new(1.0, 6.0),
                Point::new(4.0, 6.0),
                Point::new(4.5, 9.0),
                Point::new(0.5, 9.0),
            ]),
            floors: 1,
            usage: Usage::Housing,
            capacity: 1,
            age_years: 10,
            condition: 0.8,
            quality: 0.7,
        });
        let serialized = write(&world);
        assert!(serialized.starts_with("light-map\t2\n"));
        assert_eq!(read(&serialized), Ok(world));
    }

    #[test]
    fn version_one_maps_still_load_rectangular_buildings() {
        let old = "light-map\t1\nbuilding\t1\t2\t5\t5\t4\t4\t0\t2\thousing\t1\t10\t0.5\t0.5\n";
        let world = read(old).expect("legacy maps remain readable");
        assert_eq!(world.buildings[0].footprint, Footprint::Rectangle(Rect { center: Point::new(5.0, 5.0), length: 4.0, depth: 4.0, angle: 0.0 }));
    }

    #[test]
    fn an_empty_world_round_trips() {
        let world = World::new(Bounds::new(0.0, 0.0, 10.0, 20.0));
        assert_eq!(read(&write(&world)), Ok(world));
    }

    #[test]
    fn names_cannot_break_the_lines() {
        let mut world = World::new(Bounds::new(0.0, 0.0, 10.0, 10.0));
        world.cities.push(City { id: Id(1), name: "Two\tparts\nof a name".into(), outline: Polygon::default() });
        let back = read(&write(&world)).expect("still readable");
        assert_eq!(back.cities[0].name, "Two parts of a name");
    }

    #[test]
    fn problems_are_reported_with_their_line() {
        let cases = [
            ("", 1, "empty"),
            ("something else\n", 1, "not a light-map"),
            ("light-map\t1\nroad\t1\n", 2, "too few"),
            ("light-map\t1\nbounds\t0\t0\t1\t1\textra\n", 2, "too many"),
            ("light-map\t1\nbounds\t0\t0\tx\t1\n", 2, "not a valid number"),
            ("light-map\t1\nship\t1\n", 2, "unknown object"),
            ("light-map\t1\nlake\t1\tL\t3\t1\t0.5\t1,2;3,4\nlake\t1\tL\t3\t1\t0.5\t\n", 0, "ascending"),
        ];
        for (source, line, message) in cases {
            let error = read(source).expect_err(source);
            assert_eq!(error.line, line, "{source:?}");
            assert!(error.message.contains(message), "{source:?}: {error}");
        }
    }

    #[test]
    fn a_bad_point_or_choice_is_an_error() {
        let road = |class: &str, path: &str| format!("light-map\t1\nroad\t1\tN\t{class}\t2\t8\t30\t0\tasphalt\t1\t0\t0\t0.5\t{path}\n");
        assert!(read(&road("street", "1,2;3,4")).is_ok());
        assert!(read(&road("lane", "1,2")).is_err());
        assert!(read(&road("street", "1;2")).is_err());
        assert!(read(&road("street", "a,b")).is_err());
    }
}
