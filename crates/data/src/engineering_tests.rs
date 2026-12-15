//! A local engineering system (`Crs::Engineering`, #1971): read, written and measured as its own
//! metres, never as a place on the globe.

use crate::loss::LossCode;
use crate::raster::{Crs, wkt};
use crate::{Geometry, Measure};

/// A cross-section drawn in local metres: X along the section, Y the elevation.
const SECTION: &str = r#"{"type":"FeatureCollection","crs":{"type":"name","properties":{"name":"ENGINEERING"}},"features":[{"type":"Feature","properties":{"n":1},"geometry":{"type":"LineString","coordinates":[[0,0],[250.5,-40.25]]}}]}"#;

fn section() -> crate::Dataset {
    crate::io::read_geojson(SECTION, "Section").unwrap().0
}

fn line_of(ds: &crate::Dataset) -> Vec<rustgis_geom::Coord> {
    match ds.features.geometry(0) {
        Some(Geometry::Line(parts)) => parts.concat(),
        other => panic!("not a line: {other:?}"),
    }
}

#[test]
fn engineering_is_typed_in_any_case_and_saved_by_name() {
    for typed in ["engineering", "ENGINEERING", " Engineering "] {
        assert_eq!(Crs::parse(typed), Ok(Crs::Engineering), "{typed}");
    }
    assert_eq!(serde_json::to_string(&Crs::Engineering).unwrap(), "\"Engineering\"");
    assert_eq!(serde_json::from_str::<Crs>("\"Engineering\"").unwrap(), Crs::Engineering);
    assert_eq!(Crs::parse(&Crs::Engineering.code()), Ok(Crs::Engineering));
    assert_eq!(Crs::parse(&Crs::Engineering.definition_text()), Ok(Crs::Engineering));
}

#[test]
fn engineering_wkt_is_read_in_metres_only() {
    let written = wkt::to_wkt(Crs::Engineering).unwrap();
    assert_eq!(wkt::read_wkt(&written), Ok((Crs::Engineering, None)));
    let wkt2 = r#"ENGCRS["Section",EDATUM["Local"],CS[Cartesian,2],AXIS["x",east],AXIS["y",north],LENGTHUNIT["metre",1]]"#;
    assert_eq!(wkt::read_wkt(wkt2), Ok((Crs::Engineering, None)));
    let feet = wkt::read_wkt(r#"LOCAL_CS["Drawing",LOCAL_DATUM["L",32767],UNIT["foot",0.3048]]"#).unwrap_err();
    assert!(feet.contains("foot") && feet.contains("metres only"), "{feet}");
    let (crs, note) = wkt::read_wkt(r#"LOCAL_CS["Drawing"]"#).unwrap();
    assert_eq!(crs, Crs::Engineering);
    assert_eq!(note.and_then(|n| n.loss), Some(LossCode::AssumedEngineeringCrs));
}

#[test]
fn engineering_never_converts_to_a_georeferenced_system() {
    assert!(Crs::Engineering.engineering_mismatch(Crs::LonLat).is_some());
    assert!(Crs::Epsg(32633).engineering_mismatch(Crs::Engineering).is_some());
    assert_eq!(Crs::Engineering.engineering_mismatch(Crs::Engineering), None);
    assert_eq!(Crs::LonLat.engineering_mismatch(Crs::Epsg(32633)), None);
}

#[test]
fn engineering_geojson_keeps_its_coordinates_exactly() {
    let ds = section();
    assert_eq!(ds.coord_crs(), Crs::Engineering);
    assert_eq!(ds.crs, Some(Crs::Engineering));
    let line = line_of(&ds);
    assert_eq!((line[0].x, line[0].y, line[1].x, line[1].y), (0.0, 0.0, 250.5, -40.25));
}

#[test]
fn engineering_layers_write_and_read_back_in_their_own_metres() {
    let ds = section();
    let dir = tempfile::tempdir().unwrap();
    for ext in ["gpkg", "shp", "fgb"] {
        let path = dir.path().join(format!("section.{ext}"));
        crate::io::write_path_in(&ds, &path, Crs::Engineering).unwrap();
        let (back, report) = crate::io::read_path(&path).unwrap();
        assert_eq!(back.coord_crs(), Crs::Engineering, "{ext}");
        assert!(report.messages.is_empty(), "{ext}: {:?}", report.messages);
        for (a, b) in line_of(&back).iter().zip(line_of(&ds)) {
            assert!((a.x - b.x).abs() < 1e-9 && (a.y - b.y).abs() < 1e-9, "{ext}: {a:?} {b:?}");
        }
    }
    // GeoJSON (and KML, GPX, GeoParquet) are longitude/latitude, where the drawing has no place.
    let refused = crate::export_error(&ds, Crs::LonLat).unwrap();
    assert!(refused.contains("GeoPackage, Shapefile, FlatGeobuf or CSV"), "{refused}");
    // Nor is a georeferenced layer written as an engineering drawing.
    let (lonlat, _) = crate::io::read_geojson(r#"{"type":"Point","coordinates":[10,50]}"#, "P").unwrap();
    assert!(crate::export_error(&lonlat, Crs::Engineering).is_some());
}

#[test]
fn engineering_shapes_measure_in_local_metres_away_from_the_origin() {
    // Far from y = 0, where Web Mercator's plane, on which the drawing is laid, is stretched
    // 1/cos(lat) against the ellipsoid: its own metres, not the ellipsoid's.
    let square = r#"{"type":"FeatureCollection","crs":{"type":"name","properties":{"name":"ENGINEERING"}},"features":[{"type":"Feature","properties":{},"geometry":{"type":"Polygon","coordinates":[[[0,5000000],[100,5000000],[100,5000100],[0,5000100],[0,5000000]]]}}]}"#;
    let (ds, _) = crate::io::read_geojson(square, "Square").unwrap();
    let g = ds.features.geometry(0).unwrap();
    let area = ds.wgs84_measure(g, Measure::Area).unwrap().unwrap();
    assert!((area - 10_000.0).abs() < 1e-6, "{area}");
    let perimeter = ds.wgs84_measure(g, Measure::Perimeter).unwrap().unwrap();
    assert!((perimeter - 400.0).abs() < 1e-9, "{perimeter}");
}
