fn main() {
    // The UDL file is kept as the canonical human-readable interface specification
    // (docs + source of truth for Swift/Kotlin binding generation via the
    // uniffi-bindgen CLI in the Makefile).
    //
    // In proc-macro mode, uniffi::setup_scaffolding!() in lib.rs handles the Rust
    // side automatically — no uniffi::generate_scaffolding() call is needed here.
    //
    // Re-run the build script if the UDL changes so the IDE can pick up edits.
    println!("cargo:rerun-if-changed=src/focal_ffi.udl");
    println!("cargo:rerun-if-changed=build.rs");
}
