//! Compact, LZ4-compressed serialisation of the features of one tile.
//!
//! Layout of the uncompressed payload: feature count, then per feature a kind
//! code with its attributes, a geometry code and the points. Points are
//! zigzag-varint deltas of 1e-7 degree units, the first one relative to the
//! tile's south-west corner, the rest to the previous point. Last come the names: a code, then
//! length-prefixed UTF-8 strings.

use mapdata::feature::{Feature, Geometry, Kind, LonLat, Names, PlaceClass, Polygon, RoadClass};

use crate::TileId;
use crate::bytes::{ByteReader, write_signed, write_string, write_varint};
use crate::error::CodecError;
use crate::quant::Fixed;

type Result<T> = std::result::Result<T, CodecError>;

const KIND_ROAD: u8 = 0;
const KIND_BUILDING: u8 = 1;
const KIND_GREEN: u8 = 2;
const KIND_WATER: u8 = 3;
const KIND_BOUNDARY: u8 = 4;
const KIND_LAND: u8 = 5;
const KIND_PLACE: u8 = 6;

const GEOMETRY_LINE: u8 = 0;
const GEOMETRY_AREA: u8 = 1;
const GEOMETRY_POINT: u8 = 2;

/// Names of a feature: none, the local name only, or local and English.
const NAMES_NONE: u8 = 0;
const NAMES_LOCAL: u8 = 1;
const NAMES_LOCAL_AND_ENGLISH: u8 = 2;

/// Road classes in code order (`RoadClass as u8` is the index).
const ROAD_CLASSES: [RoadClass; 8] = [
    RoadClass::Motorway,
    RoadClass::Trunk,
    RoadClass::Primary,
    RoadClass::Secondary,
    RoadClass::Tertiary,
    RoadClass::Residential,
    RoadClass::Service,
    RoadClass::Path,
];

/// Place classes in code order (`PlaceClass as u8` is the index).
const PLACE_CLASSES: [PlaceClass; 6] = [
    PlaceClass::Country,
    PlaceClass::State,
    PlaceClass::City,
    PlaceClass::Town,
    PlaceClass::Village,
    PlaceClass::Locality,
];

/// Sizes in decimetres are stored as `value + 1`; zero means "unknown".
const DECIMETRES_PER_METRE: f32 = 10.0;

/// Upper bound for a decompressed tile, to reject corrupt size prefixes.
const MAX_RAW_TILE_BYTES: usize = 256 << 20;
const SIZE_PREFIX_LEN: usize = 4;

/// Serialise and compress the features of `tile`.
#[must_use]
pub fn encode_tile(tile: TileId, features: &[Feature]) -> Vec<u8> {
    let origin = tile_origin(tile);
    let mut raw = Vec::new();
    write_varint(&mut raw, features.len() as u64);
    for feature in features {
        write_kind(&mut raw, feature.kind);
        write_geometry(&mut raw, origin, &feature.geometry);
        write_names(&mut raw, feature.names.as_ref());
    }
    lz4_flex::block::compress_prepend_size(&raw)
}

/// Decompress and parse a payload written by [`encode_tile`] for the same `tile`.
///
/// # Errors
/// Any malformed, truncated or oversized input yields a [`CodecError`].
pub fn decode_tile(tile: TileId, payload: &[u8]) -> Result<Vec<Feature>> {
    let raw = decompress(payload)?;
    let origin = tile_origin(tile);
    let mut reader = ByteReader::new(&raw);
    let count = reader.count()?;
    let mut features = Vec::with_capacity(count);
    for _ in 0..count {
        let kind = read_kind(&mut reader)?;
        let geometry = read_geometry(&mut reader, origin)?;
        let names = read_names(&mut reader)?;
        features.push(Feature {
            kind,
            geometry,
            names,
        });
    }
    match reader.remaining() {
        0 => Ok(features),
        extra => Err(CodecError::TrailingBytes(extra)),
    }
}

fn decompress(payload: &[u8]) -> Result<Vec<u8>> {
    let prefix: [u8; SIZE_PREFIX_LEN] = payload
        .get(..SIZE_PREFIX_LEN)
        .and_then(|p| p.try_into().ok())
        .ok_or(CodecError::Truncated)?;
    let size = u32::from_le_bytes(prefix) as usize;
    if size > MAX_RAW_TILE_BYTES {
        return Err(CodecError::TooLarge(size));
    }
    lz4_flex::block::decompress_size_prepended(payload)
        .map_err(|e| CodecError::Decompress(e.to_string()))
}

fn tile_origin(tile: TileId) -> Fixed {
    let bounds = tile.bounds();
    Fixed::from_lonlat(LonLat {
        lon: bounds.min_lon,
        lat: bounds.min_lat,
    })
}

fn write_kind(out: &mut Vec<u8>, kind: Kind) {
    match kind {
        Kind::Road { class, width_m } => {
            out.push(KIND_ROAD);
            out.push(class as u8);
            write_optional_decimetres(out, width_m);
        }
        Kind::Building { height_m } => {
            out.push(KIND_BUILDING);
            write_optional_decimetres(out, height_m);
        }
        Kind::Green => out.push(KIND_GREEN),
        Kind::Water => out.push(KIND_WATER),
        Kind::Land => out.push(KIND_LAND),
        Kind::Boundary { admin_level } => {
            out.push(KIND_BOUNDARY);
            out.push(admin_level);
        }
        Kind::Place { class } => {
            out.push(KIND_PLACE);
            out.push(class as u8);
        }
    }
}

fn read_kind(reader: &mut ByteReader) -> Result<Kind> {
    match reader.u8()? {
        KIND_ROAD => {
            let code = reader.u8()?;
            let class =
                ROAD_CLASSES
                    .get(usize::from(code))
                    .copied()
                    .ok_or(CodecError::UnknownCode {
                        what: "road class",
                        value: code.into(),
                    })?;
            Ok(Kind::Road {
                class,
                width_m: read_optional_decimetres(reader)?,
            })
        }
        KIND_BUILDING => Ok(Kind::Building {
            height_m: read_optional_decimetres(reader)?,
        }),
        KIND_GREEN => Ok(Kind::Green),
        KIND_WATER => Ok(Kind::Water),
        KIND_LAND => Ok(Kind::Land),
        KIND_BOUNDARY => Ok(Kind::Boundary {
            admin_level: reader.u8()?,
        }),
        KIND_PLACE => {
            let code = reader.u8()?;
            let class =
                PLACE_CLASSES
                    .get(usize::from(code))
                    .copied()
                    .ok_or(CodecError::UnknownCode {
                        what: "place class",
                        value: code.into(),
                    })?;
            Ok(Kind::Place { class })
        }
        code => Err(CodecError::UnknownCode {
            what: "kind",
            value: code.into(),
        }),
    }
}

fn write_optional_decimetres(out: &mut Vec<u8>, metres: Option<f32>) {
    let stored = metres.map_or(0, |m| {
        1 + u64::from((m * DECIMETRES_PER_METRE).round() as u32)
    });
    write_varint(out, stored);
}

fn read_optional_decimetres(reader: &mut ByteReader) -> Result<Option<f32>> {
    Ok(match reader.varint()? {
        0 => None,
        stored => Some((stored - 1) as f32 / DECIMETRES_PER_METRE),
    })
}

fn write_geometry(out: &mut Vec<u8>, origin: Fixed, geometry: &Geometry) {
    match geometry {
        Geometry::Line(points) => {
            out.push(GEOMETRY_LINE);
            write_points(out, origin, points);
        }
        Geometry::Point(point) => {
            out.push(GEOMETRY_POINT);
            write_points(out, origin, std::slice::from_ref(point));
        }
        Geometry::Area(polygon) => {
            out.push(GEOMETRY_AREA);
            write_points(out, origin, &polygon.outer);
            write_varint(out, polygon.holes.len() as u64);
            for hole in &polygon.holes {
                write_points(out, origin, hole);
            }
        }
    }
}

fn read_geometry(reader: &mut ByteReader, origin: Fixed) -> Result<Geometry> {
    match reader.u8()? {
        GEOMETRY_LINE => Ok(Geometry::Line(read_points(reader, origin)?)),
        GEOMETRY_POINT => match read_points(reader, origin)?[..] {
            [point] => Ok(Geometry::Point(point)),
            _ => Err(CodecError::OutOfRange("point count")),
        },
        GEOMETRY_AREA => {
            let outer = read_points(reader, origin)?;
            let hole_count = reader.count()?;
            let holes = (0..hole_count)
                .map(|_| read_points(reader, origin))
                .collect::<Result<_>>()?;
            Ok(Geometry::Area(Polygon { outer, holes }))
        }
        code => Err(CodecError::UnknownCode {
            what: "geometry",
            value: code.into(),
        }),
    }
}

fn write_names(out: &mut Vec<u8>, names: Option<&Names>) {
    match names {
        None => out.push(NAMES_NONE),
        Some(Names {
            local,
            english: None,
        }) => {
            out.push(NAMES_LOCAL);
            write_string(out, local);
        }
        Some(Names {
            local,
            english: Some(english),
        }) => {
            out.push(NAMES_LOCAL_AND_ENGLISH);
            write_string(out, local);
            write_string(out, english);
        }
    }
}

fn read_names(reader: &mut ByteReader) -> Result<Option<Names>> {
    Ok(match reader.u8()? {
        NAMES_NONE => None,
        NAMES_LOCAL => Some(Names {
            local: reader.string()?,
            english: None,
        }),
        NAMES_LOCAL_AND_ENGLISH => Some(Names {
            local: reader.string()?,
            english: Some(reader.string()?),
        }),
        code => {
            return Err(CodecError::UnknownCode {
                what: "names",
                value: code.into(),
            });
        }
    })
}

fn write_points(out: &mut Vec<u8>, origin: Fixed, points: &[LonLat]) {
    write_varint(out, points.len() as u64);
    let mut previous = origin;
    for point in points {
        let current = Fixed::from_lonlat(*point);
        write_signed(out, i64::from(current.lon) - i64::from(previous.lon));
        write_signed(out, i64::from(current.lat) - i64::from(previous.lat));
        previous = current;
    }
}

fn read_points(reader: &mut ByteReader, origin: Fixed) -> Result<Vec<LonLat>> {
    let count = reader.count()?;
    let mut points = Vec::with_capacity(count);
    let mut previous = origin;
    for _ in 0..count {
        previous = Fixed {
            lon: apply_delta(previous.lon, reader.signed()?)?,
            lat: apply_delta(previous.lat, reader.signed()?)?,
        };
        points.push(previous.to_lonlat());
    }
    Ok(points)
}

fn apply_delta(base: i32, delta: i64) -> Result<i32> {
    i64::from(base)
        .checked_add(delta)
        .and_then(|value| i32::try_from(value).ok())
        .ok_or(CodecError::OutOfRange("coordinate"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const TOLERANCE: f64 = 1e-7;

    fn p(lon: f64, lat: f64) -> LonLat {
        LonLat { lon, lat }
    }

    fn assert_points_close(a: &[LonLat], b: &[LonLat]) {
        assert_eq!(a.len(), b.len());
        for (x, y) in a.iter().zip(b) {
            assert!(
                (x.lon - y.lon).abs() <= TOLERANCE && (x.lat - y.lat).abs() <= TOLERANCE,
                "{x:?} vs {y:?}"
            );
        }
    }

    fn assert_features_close(a: &[Feature], b: &[Feature]) {
        assert_eq!(a.len(), b.len());
        for (x, y) in a.iter().zip(b) {
            assert_eq!(x.kind, y.kind);
            match (&x.geometry, &y.geometry) {
                (Geometry::Line(l), Geometry::Line(r)) => assert_points_close(l, r),
                (Geometry::Area(l), Geometry::Area(r)) => {
                    assert_points_close(&l.outer, &r.outer);
                    assert_eq!(l.holes.len(), r.holes.len());
                    for (lh, rh) in l.holes.iter().zip(&r.holes) {
                        assert_points_close(lh, rh);
                    }
                }
                _ => panic!("geometry type changed"),
            }
        }
    }

    fn round_trip(tile: TileId, features: &[Feature]) -> Vec<Feature> {
        decode_tile(tile, &encode_tile(tile, features)).unwrap()
    }

    fn sample_tile() -> TileId {
        TileId::at(14, p(8.8, 53.07))
    }

    fn sample_features() -> Vec<Feature> {
        let ring = vec![
            p(8.800_001_3, 53.070_002),
            p(8.8005, 53.070_002),
            p(8.8005, 53.0705),
        ];
        vec![
            Feature {
                kind: Kind::Road {
                    class: RoadClass::Primary,
                    width_m: Some(7.5),
                },
                geometry: Geometry::Line(vec![
                    p(8.8, 53.07),
                    p(8.801, 53.0712),
                    p(8.7995, 53.0721),
                ]),
                names: None,
            },
            Feature {
                kind: Kind::Building {
                    height_m: Some(12.3),
                },
                geometry: Geometry::Area(Polygon::simple(ring.clone())),
                names: None,
            },
            Feature {
                kind: Kind::Water,
                geometry: Geometry::Area(Polygon {
                    outer: vec![
                        p(8.79, 53.06),
                        p(8.81, 53.06),
                        p(8.81, 53.08),
                        p(8.79, 53.08),
                    ],
                    holes: vec![ring.clone(), ring],
                }),
                names: None,
            },
            Feature {
                kind: Kind::Boundary { admin_level: 6 },
                geometry: Geometry::Line(vec![p(8.8, 53.07), p(8.9, 53.1)]),
                names: None,
            },
        ]
    }

    #[test]
    fn mixed_features_round_trip() {
        let features = sample_features();
        assert_features_close(&round_trip(sample_tile(), &features), &features);
    }

    #[test]
    fn empty_tile_round_trips() {
        assert_eq!(round_trip(sample_tile(), &[]).len(), 0);
    }

    #[test]
    fn every_kind_and_road_class_round_trips() {
        let line = Geometry::Line(vec![p(1.0, 2.0), p(1.5, 2.5)]);
        let mut kinds = vec![
            Kind::Building { height_m: None },
            Kind::Building {
                height_m: Some(0.0),
            },
            Kind::Green,
            Kind::Water,
            Kind::Land,
            Kind::Boundary { admin_level: 2 },
            Kind::Road {
                class: RoadClass::Path,
                width_m: None,
            },
        ];
        kinds.extend(ROAD_CLASSES.map(|class| Kind::Road {
            class,
            width_m: Some(3.5),
        }));
        let features: Vec<_> = kinds
            .into_iter()
            .map(|kind| Feature {
                kind,
                geometry: line.clone(),
                names: None,
            })
            .collect();
        assert_features_close(
            &round_trip(TileId::at(5, p(1.0, 2.0)), &features),
            &features,
        );
    }

    #[test]
    fn road_class_codes_match_enum_order() {
        for (index, class) in ROAD_CLASSES.iter().enumerate() {
            assert_eq!(*class as usize, index);
        }
    }

    #[test]
    fn negative_coordinates_and_far_from_origin_points() {
        let tile = TileId::at(14, p(-70.5, -33.4));
        let features = vec![Feature {
            kind: Kind::Green,
            geometry: Geometry::Line(vec![
                p(-70.5, -33.4),
                p(-179.999_999_9, -89.9),
                p(179.9, 89.9),
                p(-70.49, -33.39),
            ]),
            names: None,
        }];
        assert_features_close(&round_trip(tile, &features), &features);
    }

    #[test]
    fn extreme_sizes_saturate_instead_of_panicking() {
        let kind = Kind::Building {
            height_m: Some(-5.0),
        };
        let feature = Feature {
            kind,
            geometry: Geometry::Line(vec![p(0.0, 0.0), p(0.0, 0.1)]),
            names: None,
        };
        let decoded = round_trip(TileId::at(3, p(0.0, 0.0)), &[feature]);
        assert_eq!(
            decoded[0].kind,
            Kind::Building {
                height_m: Some(0.0)
            }
        );
    }

    #[test]
    fn compression_shrinks_repetitive_data() {
        let line: Vec<_> = (0..2000)
            .map(|i| p(8.0 + f64::from(i) * 1e-5, 53.0))
            .collect();
        let tile = TileId::at(8, p(8.0, 53.0));
        let payload = encode_tile(
            tile,
            &[Feature {
                kind: Kind::Water,
                geometry: Geometry::Line(line),
                names: None,
            }],
        );
        assert!(
            payload.len() < 2000 * 4,
            "payload was {} bytes",
            payload.len()
        );
    }

    #[test]
    fn truncated_payloads_never_panic() {
        let tile = sample_tile();
        let payload = encode_tile(tile, &sample_features());
        for len in 0..payload.len() {
            assert!(
                decode_tile(tile, &payload[..len]).is_err(),
                "prefix of {len} bytes decoded"
            );
        }
    }

    #[test]
    fn garbage_payloads_are_errors() {
        let tile = sample_tile();
        assert_eq!(decode_tile(tile, &[]), Err(CodecError::Truncated));
        assert!(matches!(
            decode_tile(tile, &[0xff; 4]),
            Err(CodecError::TooLarge(_))
        ));
        assert!(matches!(
            decode_tile(tile, &[8, 0, 0, 0, 1, 2, 3]),
            Err(CodecError::Decompress(_))
        ));
    }

    #[test]
    fn corrupt_raw_data_is_rejected() {
        let tile = sample_tile();
        let compress = lz4_flex::block::compress_prepend_size;
        // Unknown kind code.
        assert_eq!(
            decode_tile(tile, &compress(&[1, 9])),
            Err(CodecError::UnknownCode {
                what: "kind",
                value: 9
            })
        );
        // Unknown road class.
        assert_eq!(
            decode_tile(tile, &compress(&[1, KIND_ROAD, 200])),
            Err(CodecError::UnknownCode {
                what: "road class",
                value: 200
            })
        );
        // Unknown geometry code.
        assert_eq!(
            decode_tile(tile, &compress(&[1, KIND_GREEN, 7])),
            Err(CodecError::UnknownCode {
                what: "geometry",
                value: 7
            })
        );
        // Feature count larger than the data.
        assert_eq!(
            decode_tile(tile, &compress(&[200, 1])),
            Err(CodecError::Truncated)
        );
        // Trailing bytes after the last feature.
        assert_eq!(
            decode_tile(
                tile,
                &compress(&[1, KIND_GREEN, GEOMETRY_LINE, 0, NAMES_NONE, 99])
            ),
            Err(CodecError::TrailingBytes(1))
        );
        // Unknown names code.
        assert_eq!(
            decode_tile(tile, &compress(&[1, KIND_GREEN, GEOMETRY_LINE, 0, 99])),
            Err(CodecError::UnknownCode {
                what: "names",
                value: 99
            })
        );
        // A name that is not UTF-8.
        assert_eq!(
            decode_tile(
                tile,
                &compress(&[1, KIND_GREEN, GEOMETRY_LINE, 0, NAMES_LOCAL, 2, 0xFF, 0xFE])
            ),
            Err(CodecError::InvalidText)
        );
        // Unknown place class.
        assert_eq!(
            decode_tile(tile, &compress(&[1, KIND_PLACE, 77])),
            Err(CodecError::UnknownCode {
                what: "place class",
                value: 77
            })
        );
    }

    #[test]
    fn places_keep_their_class_position_and_names() {
        let place = |class, names: Option<Names>| Feature {
            kind: Kind::Place { class },
            geometry: Geometry::Point(p(139.7671, 35.6812)),
            names,
        };
        let both = Names {
            local: "東京".to_owned(),
            english: Some("Tokyo".to_owned()),
        };
        let local_only = Names {
            local: "München".to_owned(),
            english: None,
        };
        let features = vec![
            place(PlaceClass::City, Some(both)),
            place(PlaceClass::Locality, Some(local_only)),
            place(PlaceClass::Country, None),
        ];
        let tile = sample_tile();
        let decoded = decode_tile(tile, &encode_tile(tile, &features)).unwrap();
        assert_eq!(decoded.len(), 3);
        for (before, after) in features.iter().zip(&decoded) {
            assert_eq!(before.kind, after.kind);
            assert_eq!(before.names, after.names);
        }
        let Geometry::Point(point) = decoded[0].geometry else {
            panic!("not a point");
        };
        assert!(
            (point.lon - 139.7671).abs() < TOLERANCE && (point.lat - 35.6812).abs() < TOLERANCE
        );
    }

    #[test]
    fn coordinate_delta_overflow_is_rejected() {
        let mut raw = vec![1, KIND_GREEN, GEOMETRY_LINE, 1];
        write_signed(&mut raw, i64::MAX);
        write_signed(&mut raw, 0);
        let payload = lz4_flex::block::compress_prepend_size(&raw);
        assert_eq!(
            decode_tile(sample_tile(), &payload),
            Err(CodecError::OutOfRange("coordinate"))
        );
    }
}
