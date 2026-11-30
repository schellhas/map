//! Per-layer statistics of a feature set.

use std::collections::BTreeMap;

use mapdata::{Feature, Kind};

fn layer_name(kind: Kind) -> &'static str {
    match kind {
        Kind::Road { .. } => "roads",
        Kind::Building { .. } => "buildings",
        Kind::Green => "green",
        Kind::Water => "water",
        Kind::Land => "land",
        Kind::Boundary { .. } => "borders",
        Kind::Place { .. } => "places",
    }
}

/// `(features, vertices)` per layer name.
#[must_use]
pub fn per_layer(features: &[Feature]) -> BTreeMap<&'static str, (usize, usize)> {
    let mut layers: BTreeMap<&'static str, (usize, usize)> = BTreeMap::new();
    for feature in features {
        let entry = layers.entry(layer_name(feature.kind)).or_default();
        entry.0 += 1;
        entry.1 += feature.geometry.vertex_count();
    }
    layers
}

/// Prints the layer table.
pub fn print(features: &[Feature]) {
    println!("{:<10} {:>9} {:>11}", "layer", "features", "vertices");
    for (name, (count, vertices)) in per_layer(features) {
        println!("{name:<10} {count:>9} {vertices:>11}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mapdata::{Geometry, LonLat, Polygon, RoadClass};

    fn p(lon: f64) -> LonLat {
        LonLat { lon, lat: 0.0 }
    }

    #[test]
    fn counts_features_and_vertices_per_layer() {
        let features = [
            Feature {
                kind: Kind::Road {
                    class: RoadClass::Primary,
                    width_m: None,
                },
                geometry: Geometry::Line(vec![p(0.0), p(1.0), p(2.0)]),
                names: None,
            },
            Feature {
                kind: Kind::Water,
                geometry: Geometry::Area(Polygon::simple(vec![p(0.0), p(1.0), p(2.0)])),
                names: None,
            },
            Feature {
                kind: Kind::Boundary { admin_level: 2 },
                geometry: Geometry::Line(vec![p(0.0), p(1.0)]),
                names: None,
            },
        ];
        let layers = per_layer(&features);
        assert_eq!(layers["roads"], (1, 3));
        assert_eq!(layers["water"], (1, 3));
        assert_eq!(layers["borders"], (1, 2));
        assert!(!layers.contains_key("green"));
    }
}
