use std::io::Result;
use std::path::PathBuf;

fn main() -> Result<()> {
    // Locate the proto directory two levels above this crate (at workspace root).
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let workspace_root = manifest_dir
        .ancestors()
        .nth(2)
        .expect("workspace root is two levels above the crate directory");
    let proto_root = workspace_root.join("proto");

    let proto_files = [
        proto_root.join("telemetry.proto"),
        proto_root.join("workflow.proto"),
    ];

    // Re-run this script whenever any .proto file or this build script changes.
    println!("cargo:rerun-if-changed=build.rs");
    for proto in &proto_files {
        println!("cargo:rerun-if-changed={}", proto.display());
    }

    // Derive serde on every generated message type so the control-plane
    // dashboard can deserialise stored JSON payloads without extra conversion.
    //
    // Google's well-known types (Timestamp, Duration) are mapped to
    // prost-wkt-types equivalents, which implement serde::Serialize /
    // serde::Deserialize.  Without these extern_path entries, prost_build
    // would emit references to prost_types::Timestamp, which has no serde impls.
    prost_build::Config::new()
        .type_attribute(".", "#[derive(serde::Serialize, serde::Deserialize)]")
        .type_attribute(".", "#[serde(rename_all = \"snake_case\")]")
        .extern_path(".google.protobuf.Timestamp", "::prost_wkt_types::Timestamp")
        .extern_path(".google.protobuf.Duration",  "::prost_wkt_types::Duration")
        .extern_path(".google.protobuf.Value",     "::prost_wkt_types::Value")
        .compile_protos(&proto_files, &[&proto_root])?;

    Ok(())
}
