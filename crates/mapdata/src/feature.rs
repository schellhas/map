//! The renderer-facing feature model.

/// A position in degrees.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LonLat {
    pub lon: f64,
    pub lat: f64,
}

/// Axis-aligned bounds in degrees.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bbox {
    pub min_lon: f64,
    pub min_lat: f64,
    pub max_lon: f64,
    pub max_lat: f64,
}

impl Bbox {
    /// Bounds of `points`, `None` if there are none.
    pub fn from_points<'a>(points: impl IntoIterator<Item = &'a LonLat>) -> Option<Self> {
        points.into_iter().fold(None, |bounds: Option<Self>, p| {
            Some(bounds.map_or(
                Self {
                    min_lon: p.lon,
                    min_lat: p.lat,
                    max_lon: p.lon,
                    max_lat: p.lat,
                },
                |b| Self {
                    min_lon: b.min_lon.min(p.lon),
                    min_lat: b.min_lat.min(p.lat),
                    max_lon: b.max_lon.max(p.lon),
                    max_lat: b.max_lat.max(p.lat),
                },
            ))
        })
    }

    #[must_use]
    pub fn union(&self, other: &Self) -> Self {
        Self {
            min_lon: self.min_lon.min(other.min_lon),
            min_lat: self.min_lat.min(other.min_lat),
            max_lon: self.max_lon.max(other.max_lon),
            max_lat: self.max_lat.max(other.max_lat),
        }
    }

    #[must_use]
    pub fn center(&self) -> LonLat {
        LonLat {
            lon: f64::midpoint(self.min_lon, self.max_lon),
            lat: f64::midpoint(self.min_lat, self.max_lat),
        }
    }

    #[must_use]
    pub fn contains(&self, p: LonLat) -> bool {
        (self.min_lon..=self.max_lon).contains(&p.lon)
            && (self.min_lat..=self.max_lat).contains(&p.lat)
    }

    /// Area in squared degrees (only for comparing sizes).
    #[must_use]
    pub fn area(&self) -> f64 {
        (self.max_lon - self.min_lon) * (self.max_lat - self.min_lat)
    }
}

/// Road importance, from fast to slow. Drives width and zoom visibility.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum RoadClass {
    Motorway,
    Trunk,
    Primary,
    Secondary,
    Tertiary,
    Residential,
    Service,
    Path,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    /// `width_m` is the explicit `width` tag only; `None` means unknown (draw a plain line).
    Road {
        class: RoadClass,
        width_m: Option<f32>,
    },
    /// `height_m` is `None` when OSM has neither `height` nor `building:levels`.
    Building {
        height_m: Option<f32>,
    },
    Green,
    Water,
    /// Land mass from the OSM land-polygon dataset (not an OSM tag). The sea stays background.
    Land,
    /// Administrative border; `admin_level` 2 = country, 4 = state, 6 = district, 8 = municipality.
    Boundary {
        admin_level: u8,
    },
    /// A named populated place, a [`Geometry::Point`] with [`Feature::names`].
    Place {
        class: PlaceClass,
    },
}

/// The kind of a named place, from the biggest to the smallest. Drives zoom visibility and the
/// size of its label.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum PlaceClass {
    Country,
    State,
    City,
    Town,
    Village,
    /// Suburbs, quarters, neighbourhoods and hamlets.
    Locality,
}

/// A ring-bounded area, possibly with holes. Rings do not repeat their closing point.
#[derive(Clone, Debug, PartialEq)]
pub struct Polygon {
    pub outer: Vec<LonLat>,
    pub holes: Vec<Vec<LonLat>>,
}

impl Polygon {
    /// A polygon without holes.
    #[must_use]
    pub fn simple(outer: Vec<LonLat>) -> Self {
        Self {
            outer,
            holes: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Geometry {
    Line(Vec<LonLat>),
    Area(Polygon),
    /// A single position (a place label).
    Point(LonLat),
}

impl Geometry {
    #[must_use]
    pub fn bbox(&self) -> Option<Bbox> {
        match self {
            Self::Line(points) => Bbox::from_points(points),
            Self::Area(polygon) => Bbox::from_points(&polygon.outer),
            Self::Point(point) => Bbox::from_points([point]),
        }
    }

    /// Total vertex count including holes.
    #[must_use]
    pub fn vertex_count(&self) -> usize {
        match self {
            Self::Line(points) => points.len(),
            Self::Area(p) => p.outer.len() + p.holes.iter().map(Vec::len).sum::<usize>(),
            Self::Point(_) => 1,
        }
    }
}

/// What a thing is called: the name as written on site, and an English name where OSM has one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Names {
    pub local: String,
    pub english: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Feature {
    pub kind: Kind,
    pub geometry: Geometry,
    /// Only places carry names so far.
    pub names: Option<Names>,
}

impl Feature {
    /// A feature without a name.
    #[must_use]
    pub fn new(kind: Kind, geometry: Geometry) -> Self {
        Self {
            kind,
            geometry,
            names: None,
        }
    }

    #[must_use]
    pub fn bbox(&self) -> Option<Bbox> {
        self.geometry.bbox()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(lon: f64, lat: f64) -> LonLat {
        LonLat { lon, lat }
    }

    #[test]
    fn bbox_of_points_and_union() {
        let a = Bbox::from_points(&[p(1.0, 5.0), p(3.0, 2.0)]).unwrap();
        assert_eq!(
            (a.min_lon, a.min_lat, a.max_lon, a.max_lat),
            (1.0, 2.0, 3.0, 5.0)
        );
        let b = Bbox::from_points(&[p(0.0, 4.0)]).unwrap();
        let u = a.union(&b);
        assert_eq!((u.min_lon, u.max_lat), (0.0, 5.0));
        assert!(Bbox::from_points(&[]).is_none());
    }

    #[test]
    fn center_contains_and_area() {
        let b = Bbox::from_points(&[p(0.0, 0.0), p(4.0, 2.0)]).unwrap();
        assert_eq!(b.center(), p(2.0, 1.0));
        assert!(b.contains(p(1.0, 1.0)) && !b.contains(p(5.0, 1.0)));
        assert!((b.area() - 8.0).abs() < 1e-12);
    }

    #[test]
    fn a_point_has_a_degenerate_bbox_and_one_vertex() {
        let g = Geometry::Point(p(3.0, 4.0));
        assert_eq!(g.vertex_count(), 1);
        let b = g.bbox().unwrap();
        assert_eq!(
            (b.min_lon, b.max_lon, b.min_lat, b.max_lat),
            (3.0, 3.0, 4.0, 4.0)
        );
    }

    #[test]
    fn geometry_counts_vertices_including_holes() {
        let ring = vec![p(0.0, 0.0), p(1.0, 0.0), p(1.0, 1.0)];
        let g = Geometry::Area(Polygon {
            outer: ring.clone(),
            holes: vec![ring],
        });
        assert_eq!(g.vertex_count(), 6);
        assert_eq!(g.bbox().unwrap().max_lon, 1.0);
    }
}
