//! With the `firmware` feature, compiles the firmware's six arm solutions from the pinned `third_party/SmoothieV2`
//! checkout plus a C ABI shim (plan 03 step 3.4). Without it, builds nothing.
fn main() {
    println!("cargo:rerun-if-changed=shim");
    if std::env::var_os("CARGO_FEATURE_FIRMWARE").is_none() {
        return;
    }
    let root = std::path::PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("manifest dir"))
        .join("../../third_party/SmoothieV2/Firmware/src");
    let solutions = root.join("robot/arm_solutions");
    let names = ["Cartesian", "HBot", "CoreXZ", "LinearDelta", "RotaryDelta", "MorganSCARA"];
    let mut build = cc::Build::new();
    // The shim headers come first so that they replace the firmware's runtime classes.
    build.cpp(true).std("c++17").warnings(false).include("shim/include");
    build.include(&root).include(root.join("robot")).include(root.join("libs")).include(&solutions);
    for name in names {
        let file = solutions.join(format!("{name}Solution.cpp"));
        println!("cargo:rerun-if-changed={}", file.display());
        build.file(file);
    }
    let vector = root.join("libs/Vector3.cpp");
    println!("cargo:rerun-if-changed={}", vector.display());
    build.file(vector).file("shim/parity.cpp").compile("firmware_arm_solutions");
}
