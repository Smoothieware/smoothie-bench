//! Package identity and legacy round trips.
use bench_config::{package::Package, MACHINE_TEMPLATES};

#[test]
fn every_template_reassembles_without_loss() {
    for source in MACHINE_TEMPLATES {
        let model = source.definition().unwrap();
        let package = Package::split(&model).unwrap();
        let main: toml::Table = package.machine.parse().unwrap();
        assert_eq!(main["schema_version"].as_integer(), Some(3));
        for link in main["tree"]["links"].as_array().unwrap() {
            assert!(link.get("visual").is_none());
            assert!(link.get("collision").is_none());
        }
        let restored = package.resolve().unwrap();
        assert_eq!(model, restored, "{}", source.template_id);
        assert_eq!(package, Package::split(&restored).unwrap());
    }
}

#[test]
fn changed_geometry_requires_a_new_manifest() {
    let mut package = Package::split(&MACHINE_TEMPLATES[0].definition().unwrap()).unwrap();
    package.geometry.push_str("\n# external edit");
    assert!(package.resolve().unwrap_err().to_string().contains("geometry.toml"));
}
