//! Compiles the thin C++ layer over OpenCascade. This is scaffolding: it goes when the Rust kernel covers every call.
use std::path::PathBuf;

const LIBS: &[&str] = &[
    "TKernel", "TKMath", "TKG2d", "TKG3d", "TKGeomBase", "TKBRep", "TKGeomAlgo", "TKTopAlgo", "TKPrim", "TKBO", "TKBool",
    "TKShHealing", "TKMesh", "TKHLR", "TKXSBase", "TKDESTEP", "TKDEIGES",
];

fn main() {
    println!("cargo:rerun-if-changed=cpp/kernel.cpp");
    println!("cargo:rerun-if-env-changed=DIMENSION_OCCT");
    let here = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let occt = std::env::var("DIMENSION_OCCT").map(PathBuf::from).unwrap_or_else(|_| here.join("../../deps/occt/opencascade-8.0.1-vc14-64"));
    assert!(occt.join("inc").is_dir(), "OpenCascade headers not found in {}. Set DIMENSION_OCCT.", occt.display());
    cc::Build::new().cpp(true).std("c++17").include(occt.join("inc")).file("cpp/kernel.cpp").define("NOMINMAX", None).flag_if_supported("/EHsc").flag_if_supported("/wd4996").compile("dimension_kernel_cpp");
    // Link files and libraries come from tools/runtime-libs.ps1, so both versions of the program run on one kernel.
    println!("cargo:rustc-link-search=native={}", here.join("../../deps/link").display());
    for name in LIBS {
        println!("cargo:rustc-link-lib=dylib={name}");
    }
}
