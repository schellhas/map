//! Groups features into spatial chunks and builds their meshes.

use std::collections::HashMap;

use mapdata::{Bbox, Feature, Geometry, Kind, LonLat};

use crate::label::{self, Label};
use crate::space::ChunkSpace;
use crate::style::{DEFAULT_BUILDING_HEIGHT_M, Role, plain};
use crate::vertex::MeshData;
use crate::{buildings, ground, lines};

/// Chunk edge length in degrees (about 1.3 x 2.2 km at 53 degrees latitude).
pub const CHUNK_DEG: f64 = 0.02;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct ChunkKey {
    x: i32,
    y: i32,
}

impl ChunkKey {
    fn of(p: LonLat) -> Self {
        Self {
            x: (p.lon / CHUNK_DEG).floor() as i32,
            y: (p.lat / CHUNK_DEG).floor() as i32,
        }
    }

    fn space(self) -> ChunkSpace {
        let lon = (f64::from(self.x) + 0.5) * CHUNK_DEG;
        let lat = (f64::from(self.y) + 0.5) * CHUNK_DEG;
        ChunkSpace::new(lat.to_radians(), lon.to_radians())
    }
}

/// Meshes of one spatial chunk. Drawn in this order: ground, buildings, lines.
#[derive(Clone, Debug)]
pub struct Chunk {
    pub space: ChunkSpace,
    /// Bounding radius around the chunk centre, in metres.
    pub radius_m: f64,
    /// Flat fills (triangles): water, green areas.
    pub ground: MeshData,
    /// Extruded buildings (triangles).
    pub buildings: MeshData,
    /// Roads and rivers (line list).
    pub lines: MeshData,
    /// Everything named in this chunk: drawn as text and selectable.
    pub labels: Vec<Label>,
}

fn add_feature(chunk: &mut Chunk, feature: &Feature) {
    let space = chunk.space;
    chunk.labels.extend(Label::of(feature));
    match (feature.kind, &feature.geometry) {
        (Kind::Road { class, .. }, Geometry::Line(points)) => {
            lines::add_polyline(&mut chunk.lines, &space, points, plain(Role::road(class)));
        }
        (Kind::Boundary { admin_level }, Geometry::Line(points)) => {
            lines::add_polyline(
                &mut chunk.lines,
                &space,
                points,
                plain(Role::boundary(admin_level)),
            );
        }
        (Kind::Water, Geometry::Line(points)) => {
            lines::add_polyline(&mut chunk.lines, &space, points, plain(Role::WaterLine));
        }
        (Kind::Water, Geometry::Area(polygon)) => {
            ground::add_area(&mut chunk.ground, &space, polygon, plain(Role::Water));
        }
        (Kind::Land, Geometry::Area(polygon)) => {
            ground::add_area(&mut chunk.ground, &space, polygon, plain(Role::Land));
        }
        (Kind::Green, Geometry::Area(polygon)) => {
            ground::add_area(&mut chunk.ground, &space, polygon, plain(Role::Green));
        }
        (Kind::Building { height_m }, Geometry::Area(polygon)) => {
            let height = height_m.map_or(DEFAULT_BUILDING_HEIGHT_M, f64::from);
            buildings::add_building(&mut chunk.buildings, &space, polygon, height);
        }
        _ => {}
    }
}

fn build_from<'a>(
    space: ChunkSpace,
    features: impl IntoIterator<Item = &'a Feature>,
) -> Option<Chunk> {
    let mut chunk = Chunk {
        space,
        radius_m: 0.0,
        ground: MeshData::default(),
        buildings: MeshData::default(),
        lines: MeshData::default(),
        labels: Vec::new(),
    };
    // Land is the base layer: it must be drawn before water and green areas on top of it.
    let mut ordered: Vec<&Feature> = features.into_iter().collect();
    ordered.sort_by_key(|feature| !matches!(feature.kind, Kind::Land));
    for feature in ordered {
        add_feature(&mut chunk, feature);
    }
    chunk.radius_m = chunk
        .ground
        .max_extent()
        .max(chunk.buildings.max_extent())
        .max(chunk.lines.max_extent())
        .max(label::max_extent(&space, &chunk.labels));
    (chunk.radius_m > 0.0 || !chunk.labels.is_empty()).then_some(chunk)
}

/// Builds one [`Chunk`] around `space` from all `features`; `None` when they
/// produce no geometry.
#[must_use]
pub fn build_chunk(space: ChunkSpace, features: &[Feature]) -> Option<Chunk> {
    build_from(space, features)
}

/// Builds one [`Chunk`] per occupied grid cell (of each feature's bbox centre);
/// chunks without geometry are dropped.
#[must_use]
pub fn build_chunks(features: &[Feature]) -> Vec<Chunk> {
    let mut cells: HashMap<ChunkKey, Vec<&Feature>> = HashMap::new();
    for feature in features {
        if let Some(bbox) = feature.bbox() {
            cells
                .entry(ChunkKey::of(bbox.center()))
                .or_default()
                .push(feature);
        }
    }
    cells
        .into_iter()
        .filter_map(|(key, group)| build_from(key.space(), group))
        .collect()
}

/// A chunk that draws just `outlines` in the highlight colour, centred on them; `None` if there
/// is nothing to draw. Used for the outline of the selected thing, wherever it is.
#[must_use]
pub fn highlight_chunk(outlines: &[Vec<LonLat>]) -> Option<Chunk> {
    let bounds = Bbox::from_points(outlines.iter().flatten())?;
    let centre = bounds.center();
    let space = ChunkSpace::new(centre.lat.to_radians(), centre.lon.to_radians());
    let mut lines = MeshData::default();
    for outline in outlines {
        lines::add_polyline(&mut lines, &space, outline, plain(Role::Highlight));
    }
    let radius_m = lines.max_extent();
    (!lines.is_empty()).then(|| Chunk {
        space,
        radius_m,
        ground: MeshData::default(),
        buildings: MeshData::default(),
        lines,
        labels: Vec::new(),
    })
}

/// Centre of the area covered by `chunks`, as `(lat, lon)` in radians.
#[must_use]
pub fn centroid(chunks: &[Chunk]) -> Option<(f64, f64)> {
    let bounds = |f: fn(&Chunk) -> f64| {
        let (min, max) = chunks
            .iter()
            .map(f)
            .fold((f64::MAX, f64::MIN), |(lo, hi), v| (lo.min(v), hi.max(v)));
        f64::midpoint(min, max)
    };
    (!chunks.is_empty()).then(|| {
        (
            bounds(|c| c.space.center_lat),
            bounds(|c| c.space.center_lon),
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ground::tests::square;
    use crate::ground::tests::square_with_hole;
    use mapdata::{Polygon, RoadClass};

    fn building(lon: f64, lat: f64) -> Feature {
        Feature {
            kind: Kind::Building {
                height_m: Some(10.0),
            },
            geometry: Geometry::Area(square(lon, lat, 0.0002)),
            names: None,
        }
    }

    #[test]
    fn nearby_features_share_a_chunk_and_distant_ones_do_not() {
        let chunks = build_chunks(&[
            building(8.801, 53.071),
            building(8.802, 53.072),
            building(8.9, 53.2),
        ]);
        assert_eq!(chunks.len(), 2);
    }

    #[test]
    fn each_kind_lands_in_its_own_mesh() {
        let (lon, lat) = (8.801, 53.071);
        let features = [
            building(lon, lat),
            Feature {
                kind: Kind::Water,
                geometry: Geometry::Area(square(lon, lat, 0.0004)),
                names: None,
            },
            Feature {
                kind: Kind::Green,
                geometry: Geometry::Area(square(lon, lat, 0.0004)),
                names: None,
            },
            Feature {
                kind: Kind::Road {
                    class: RoadClass::Primary,
                    width_m: None,
                },
                geometry: Geometry::Line(vec![
                    LonLat { lon, lat },
                    LonLat {
                        lon: lon + 0.001,
                        lat,
                    },
                ]),
                names: None,
            },
        ];
        let chunks = build_chunks(&features);
        assert_eq!(chunks.len(), 1);
        let c = &chunks[0];
        assert_eq!(c.ground.vertices.len(), 8, "water + green");
        assert!(!c.buildings.is_empty());
        assert_eq!(c.lines.indices.len(), 2);
        assert!(c.radius_m > 10.0 && c.radius_m < 2_000.0, "{}", c.radius_m);
    }

    #[test]
    fn land_is_drawn_before_water_and_green_whatever_the_input_order() {
        let (lon, lat) = (8.801, 53.071);
        let area = |kind| Feature {
            kind,
            geometry: Geometry::Area(square(lon, lat, 0.0004)),
            names: None,
        };
        let chunk = build_chunk(space(), &[area(Kind::Water), area(Kind::Land)]).unwrap();
        assert_eq!(chunk.ground.vertices.len(), 8);
        assert_eq!(chunk.ground.vertices[0].paint, plain(Role::Land));
        assert_eq!(chunk.ground.vertices[4].paint, plain(Role::Water));
    }

    #[test]
    fn a_place_becomes_a_label_and_keeps_the_chunk_alive() {
        use mapdata::{Names, PlaceClass};
        let place = Feature {
            kind: Kind::Place {
                class: PlaceClass::Town,
            },
            geometry: Geometry::Point(LonLat {
                lon: 8.801,
                lat: 53.071,
            }),
            names: Some(Names {
                local: "Tokyo".to_owned(),
                english: None,
            }),
        };
        let chunk = build_chunk(space(), &[place]).expect("labels count as content");
        assert_eq!(chunk.labels.len(), 1);
        assert!(chunk.ground.is_empty() && chunk.buildings.is_empty() && chunk.lines.is_empty());
    }

    #[test]
    fn the_highlight_chunk_draws_the_outlines_in_the_highlight_role() {
        let outline = vec![
            LonLat {
                lon: 8.80,
                lat: 53.07,
            },
            LonLat {
                lon: 8.82,
                lat: 53.07,
            },
            LonLat {
                lon: 8.82,
                lat: 53.09,
            },
        ];
        let chunk = highlight_chunk(&[outline]).unwrap();
        assert_eq!(chunk.lines.indices.len(), 4, "two segments");
        assert!(chunk.ground.is_empty() && chunk.buildings.is_empty());
        assert!(
            chunk
                .lines
                .vertices
                .iter()
                .all(|v| v.paint == plain(Role::Highlight))
        );
        assert!(chunk.radius_m > 1_000.0);
        assert!(highlight_chunk(&[]).is_none());
        assert!(
            highlight_chunk(&[vec![LonLat { lon: 1.0, lat: 1.0 }]]).is_none(),
            "a single point has no line"
        );
    }

    #[test]
    fn missing_height_uses_the_default() {
        let mut feature = building(8.801, 53.071);
        feature.kind = Kind::Building { height_m: None };
        let with_default = &build_chunks(&[feature])[0];
        let explicit = &build_chunks(&[Feature {
            kind: Kind::Building {
                height_m: Some(DEFAULT_BUILDING_HEIGHT_M as f32),
            },
            ..building(8.801, 53.071)
        }])[0];
        assert_eq!(with_default.buildings.vertices, explicit.buildings.vertices);
    }

    #[test]
    fn unusable_features_produce_no_chunks() {
        let degenerate = Feature {
            kind: Kind::Green,
            geometry: Geometry::Area(Polygon::simple(vec![LonLat {
                lon: 8.8,
                lat: 53.0,
            }])),
            names: None,
        };
        assert!(build_chunks(&[degenerate]).is_empty());
        assert!(build_chunks(&[]).is_empty());
    }

    #[test]
    fn centroid_is_the_middle_of_the_chunk_centres() {
        let chunks = build_chunks(&[building(8.70, 53.00), building(8.90, 53.20)]);
        let (lat, lon) = centroid(&chunks).unwrap();
        assert!(
            (lat.to_degrees() - 53.1).abs() < 0.03,
            "{}",
            lat.to_degrees()
        );
        assert!(
            (lon.to_degrees() - 8.8).abs() < 0.03,
            "{}",
            lon.to_degrees()
        );
        assert!(centroid(&[]).is_none());
    }

    fn line(kind: Kind) -> Feature {
        let (lon, lat) = (8.801, 53.071);
        Feature {
            kind,
            geometry: Geometry::Line(vec![
                LonLat { lon, lat },
                LonLat {
                    lon: lon + 0.001,
                    lat,
                },
            ]),
            names: None,
        }
    }

    fn space() -> ChunkSpace {
        ChunkSpace::new(53.071_f64.to_radians(), 8.801_f64.to_radians())
    }

    #[test]
    fn build_chunk_is_none_without_usable_geometry() {
        let degenerate = Feature {
            kind: Kind::Water,
            geometry: Geometry::Line(vec![LonLat {
                lon: 8.8,
                lat: 53.0,
            }]),
            names: None,
        };
        assert!(build_chunk(space(), &[]).is_none());
        assert!(build_chunk(space(), &[degenerate]).is_none());
    }

    #[test]
    fn build_chunk_routes_every_kind_to_its_layer() {
        let road = line(Kind::Road {
            class: RoadClass::Primary,
            width_m: Some(7.0),
        });
        let boundary = line(Kind::Boundary { admin_level: 4 });
        let river = line(Kind::Water);
        let only = |f: &Feature| build_chunk(space(), std::slice::from_ref(f)).unwrap();

        for feature in [&road, &boundary, &river] {
            let c = only(feature);
            assert_eq!(c.lines.indices.len(), 2);
            assert!(c.ground.is_empty() && c.buildings.is_empty());
        }
        assert_eq!(
            only(&road).lines.vertices[0].paint,
            plain(Role::RoadPrimary)
        );
        assert_eq!(
            only(&boundary).lines.vertices[0].paint,
            plain(Role::BoundaryRegion)
        );
        assert_eq!(only(&river).lines.vertices[0].paint, plain(Role::WaterLine));

        let area = |kind| Feature {
            kind,
            geometry: building(8.801, 53.071).geometry,
            names: None,
        };
        for kind in [Kind::Water, Kind::Green] {
            let c = only(&area(kind));
            assert!(!c.ground.is_empty() && c.buildings.is_empty() && c.lines.is_empty());
        }
        let c = only(&building(8.801, 53.071));
        assert!(!c.buildings.is_empty() && c.ground.is_empty() && c.lines.is_empty());
    }

    #[test]
    fn build_chunk_keeps_features_in_one_chunk_regardless_of_distance() {
        let chunk = build_chunk(space(), &[building(8.801, 53.071), building(8.9, 53.2)]).unwrap();
        assert_eq!(chunk.buildings.vertices.len(), 2 * 20);
        assert!(chunk.radius_m > 10_000.0, "{}", chunk.radius_m);
    }

    #[test]
    fn build_chunk_handles_holes() {
        let area = |kind| Feature {
            kind,
            geometry: Geometry::Area(square_with_hole(8.801, 53.071, 0.0004)),
            names: None,
        };
        let water = build_chunk(space(), &[area(Kind::Water)]).unwrap();
        assert_eq!(water.ground.vertices.len(), 8);
        let courtyard = build_chunk(
            space(),
            &[area(Kind::Building {
                height_m: Some(9.0),
            })],
        )
        .unwrap();
        assert_eq!(courtyard.buildings.vertices.len(), 8 + 2 * 16);
    }

    #[test]
    fn grouping_uses_the_bbox_centre_not_the_first_vertex() {
        // First vertex lies in the cell west of 8.80, but the bbox centre is east of it.
        let straddling = Feature {
            kind: Kind::Boundary { admin_level: 8 },
            geometry: Geometry::Line(vec![
                LonLat {
                    lon: 8.799,
                    lat: 53.011,
                },
                LonLat {
                    lon: 8.811,
                    lat: 53.011,
                },
            ]),
            names: None,
        };
        let neighbour = building(8.805, 53.011);
        assert_eq!(build_chunks(&[straddling, neighbour]).len(), 1);
    }
}
