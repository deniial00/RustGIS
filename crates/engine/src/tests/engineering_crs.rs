//! A local engineering drawing (#1971): a cross-section in local metres has a map of its own,
//! with no basemap; tools that work in its plane take it, those that work on the globe refuse
//! it; it is measured and exported in its own metres; it is saved and reopened as it is.

use rustgis_data::raster::Crs;
use rustgis_data::{Geometry, GeometryType};
use rustgis_map::{Basemap, Projection};
use serde_json::{Value, json};

use crate::{Project, Session};

/// A directory of its own for a test's files, removed when dropped.
struct Dir(std::path::PathBuf);

impl Dir {
    fn new(name: &str) -> Dir {
        let path = std::env::temp_dir().join(format!("rustgis-engineering-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        Dir(path)
    }

    fn file(&self, name: &str) -> String {
        self.0.join(name).display().to_string()
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A geological section in local metres: a 100 m square far from y = 0, where Web Mercator's
/// plane, which the drawing is laid on, is stretched against the ellipsoid.
const SECTION: &str = r#"{"type":"FeatureCollection","crs":{"type":"name","properties":{"name":"ENGINEERING"}},"features":[{"type":"Feature","properties":{"n":1},"geometry":{"type":"Polygon","coordinates":[[[0,5000000],[100,5000000],[100,5000100],[0,5000100],[0,5000000]]]}}]}"#;

const PLACES: &str =
    r#"{"type":"FeatureCollection","features":[{"type":"Feature","properties":{},"geometry":{"type":"Point","coordinates":[10,50]}}]}"#;

fn add(s: &mut Session, name: &str, text: &str) -> Value {
    s.run("layer.addDataText", &json!({"fileName": format!("{name}.geojson"), "text": text})).unwrap()
}

fn said_since(s: &Session, mark: u64) -> String {
    s.notices_since(mark).iter().map(|n| n.text.clone()).collect::<Vec<_>>().join("\n")
}

fn ring_of(s: &Session, layer: &str) -> Vec<rustgis_geom::Coord> {
    let l = s.map().layer_by_name(layer).unwrap();
    match l.dataset.features.geometry(0) {
        Some(Geometry::Polygon(polys)) => polys[0][0].clone(),
        other => panic!("{other:?}"),
    }
}

#[test]
fn an_engineering_drawing_takes_an_empty_map() {
    let mut s = Session::new(Project::default());
    let maps = s.project.maps.len();
    let mark = s.notice_mark();
    add(&mut s, "Section", SECTION);
    assert_eq!(s.project.maps.len(), maps);
    assert_eq!(s.map().projection, Projection::Engineering);
    assert_eq!(s.map().basemap, Basemap::Blank);
    assert!(!s.map().draws_world_outline());
    assert!(said_since(&s, mark).contains("local engineering drawing"), "{}", said_since(&s, mark));
    let l = s.map().layer_by_name("Section").unwrap();
    assert_eq!(l.dataset.coord_crs(), Crs::Engineering);
    assert_eq!(ring_of(&s, "Section")[2], rustgis_geom::Coord::new(100.0, 5_000_100.0));
}

/// An empty map's web basemap is a place on the globe: a drawing readied there leaves it out.
#[test]
fn an_engineering_drawing_takes_an_empty_map_without_its_web_basemap() {
    let mut s = Session::new(Project::default());
    let osm = rustgis_map::TileLayer::new("OSM", rustgis_map::TileKind::Raster, "https://tile.example/{z}/{x}/{y}.png");
    s.map_mut().tiles.push(osm);
    let maps = s.project.maps.len();
    add(&mut s, "Section", SECTION);
    assert_eq!((s.project.maps.len(), s.map().projection.clone()), (maps, Projection::Engineering));
    assert!(s.map().tiles.is_empty());
}

#[test]
fn engineering_and_georeferenced_layers_get_maps_of_their_own() {
    let mut s = Session::new(Project::default());
    s.run("project.sample", &json!({})).unwrap();
    let maps = s.project.maps.len();
    let mark = s.notice_mark();
    add(&mut s, "Section", SECTION);
    assert_eq!(s.project.maps.len(), maps + 1);
    assert_eq!(s.map().projection, Projection::Engineering);
    assert!(said_since(&s, mark).contains("added to a new map"), "{}", said_since(&s, mark));
    add(&mut s, "Places", PLACES);
    assert_eq!(s.project.maps.len(), maps + 2);
    assert_eq!(s.map().projection, Projection::WebMercator);
    assert!(s.map().layer_by_name("Places").is_some());
    assert!(s.undo());
    assert_eq!(s.project.maps.len(), maps + 1);
    // The engineering map can't be switched to a projection of the globe, nor a georeferenced map
    // to the engineering one.
    s.project.active_map = maps;
    assert!(s.run("map.projection", &json!({"type": "globe"})).unwrap_err().contains("local engineering drawing"));
    s.project.active_map = 0;
    assert!(s.run("map.projection", &json!({"type": "engineering"})).is_err());
}

#[test]
fn an_engineering_project_is_saved_and_reopened_as_it_is() {
    let dir = Dir::new("save");
    let path = dir.file("section.rgis");
    let mut s = Session::new(Project::default());
    add(&mut s, "Section", SECTION);
    s.run("project.saveAs", &json!({"path": path})).unwrap();
    let saved: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    let requires = saved["requires"].as_array().unwrap();
    assert!(requires.contains(&json!("engineering-crs")) && requires.contains(&json!("native-coordinates")), "{requires:?}");
    let ring = ring_of(&s, "Section");
    let mut again = Session::new(Project::default());
    again.run("project.open", &json!({"path": path})).unwrap();
    assert_eq!(again.map().projection, Projection::Engineering);
    assert_eq!(again.map().layer_by_name("Section").unwrap().dataset.coord_crs(), Crs::Engineering);
    assert_eq!(ring_of(&again, "Section"), ring);
}

#[test]
fn tools_work_on_an_engineering_drawing_in_its_plane_only() {
    let mut s = Session::new(Project::default());
    add(&mut s, "Section", SECTION);
    s.run("gp.run", &json!({"tool": "buffer", "params": {"input": "Section", "distance": 0.01}})).unwrap();
    let buffer = s.map().layers.iter().find(|l| l.name != "Section").unwrap();
    assert_eq!(buffer.dataset.coord_crs(), Crs::Engineering);
    // A tool that works on the globe refuses it.
    let error =
        s.run("gp.run", &json!({"tool": "tabulateIntersection", "params": {"zones": "Section", "classes": "Section"}})).unwrap_err();
    assert!(error.contains("works on the globe"), "{error}");
    let error = s.run("gp.run", &json!({"tool": "calculateGeometry", "params": {"input": "Section"}})).unwrap_err();
    assert!(error.contains("Calculate Geometry measures it in metres"), "{error}");
    // Count Points measures what it summarizes on the ground.
    let error = s.run("gp.run", &json!({"tool": "countPoints", "params": {"polygons": "Section", "points": "Section"}})).unwrap_err();
    assert!(error.contains("works on the globe"), "{error}");
    // Nor is it combined with a layer that has a place on the globe (only a script could put
    // both on one map).
    let (places, _) = rustgis_data::io::read_geojson(PLACES, "Places").unwrap();
    s.map_mut().add_dataset(places);
    let error = s.run("gp.run", &json!({"tool": "clip", "params": {"input": "Section", "clip": "Places"}})).unwrap_err();
    assert!(error.contains("can't combine them"), "{error}");
}

/// Dissolve's line lengths are the drawing's own metres, not the ellipsoid's.
#[test]
fn dissolving_engineering_lines_measures_them_in_local_metres() {
    let mut s = Session::new(Project::default());
    let lines = SECTION.replace(
        r#""Polygon","coordinates":[[[0,5000000],[100,5000000],[100,5000100],[0,5000100],[0,5000000]]]"#,
        r#""LineString","coordinates":[[0,5000000],[300,5000400]]"#,
    );
    add(&mut s, "Faults", &lines);
    s.run("gp.run", &json!({"tool": "dissolve", "params": {"input": "Faults"}})).unwrap();
    let out = s.map().layers.iter().find(|l| l.name != "Faults").unwrap();
    assert_eq!(out.dataset.coord_crs(), Crs::Engineering);
    let km = out.dataset.value(0, out.dataset.field_index("length_km").unwrap()).as_f64().unwrap();
    assert!((km - 0.5).abs() < 1e-9, "{km}");
}

#[test]
fn calculate_geometry_measures_an_engineering_drawing_in_local_metres() {
    let mut s = Session::new(Project::default());
    add(&mut s, "Section", SECTION);
    s.run("edit.enable", &json!({"on": true})).unwrap();
    let area = json!({"layer": "Section", "field": "a", "create": true, "property": "area", "unit": "m2", "scope": "all"});
    let reply = s.run("edit.calculateGeometry", &area).unwrap();
    assert_eq!(reply["unplaced"], 0);
    let ds = &s.map().layer_by_name("Section").unwrap().dataset;
    let a = ds.value(0, ds.field_index("a").unwrap()).as_f64().unwrap();
    assert!((a - 10_000.0).abs() < 1e-6, "{a}");
    let again = json!({"epsg": 32633, "overwrite": true, "create": false, "field": "a", "layer": "Section", "property": "area", "unit": "m2", "scope": "all"});
    assert!(s.run("edit.calculateGeometry", &again).unwrap_err().contains("local engineering system"));
    // A point's X in its own metres; in degrees it has none.
    let wells = SECTION.replace(
        r#""Polygon","coordinates":[[[0,5000000],[100,5000000],[100,5000100],[0,5000100],[0,5000000]]]"#,
        r#""Point","coordinates":[250.5,-40.25]"#,
    );
    add(&mut s, "Wells", &wells);
    let x =
        |unit: &str| json!({"layer": "Wells", "field": format!("x_{unit}"), "create": true, "property": "x", "unit": unit, "scope": "all"});
    assert!(s.run("edit.calculateGeometry", &x("deg")).unwrap_err().contains("no place on the globe"));
    s.run("edit.calculateGeometry", &x("projected")).unwrap();
    let ds = &s.map().layer_by_name("Wells").unwrap().dataset;
    assert_eq!(ds.value(0, ds.field_index("x_projected").unwrap()).as_f64(), Some(250.5));
}

#[test]
fn an_engineering_drawing_exports_only_where_it_keeps_its_metres() {
    let dir = Dir::new("export");
    let mut s = Session::new(Project::default());
    add(&mut s, "Section", SECTION);
    let error = s.run("share.exportLayer", &json!({"layer": "Section", "path": dir.file("s.geojson")})).unwrap_err();
    assert!(error.contains("GeoPackage, Shapefile, FlatGeobuf or CSV"), "{error}");
    let gpkg = dir.file("s.gpkg");
    s.run("share.exportLayer", &json!({"layer": "Section", "path": gpkg})).unwrap();
    let (back, _) = rustgis_data::io::read_path(std::path::Path::new(&gpkg)).unwrap();
    assert_eq!(back.coord_crs(), Crs::Engineering);
    assert_eq!(back.geometry_type, GeometryType::Polygon);
}
