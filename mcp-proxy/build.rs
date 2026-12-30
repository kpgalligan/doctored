//! Builds the Blood helper as the app build does (`scripts/build_mcp_helper.sh`) and names it to
//! the tests as `DOCTORED_MCP`.

use std::env;
use std::path::PathBuf;
use std::process::Command;

fn main() {
    let here = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").expect("cargo sets it"));
    let helper = PathBuf::from(env::var_os("OUT_DIR").expect("cargo sets it")).join("doctored-mcp");
    let script = here.join("../scripts/build_mcp_helper.sh");
    for input in ["src", "package.blood"] {
        println!("cargo:rerun-if-changed={}", here.join(input).display());
    }
    println!("cargo:rerun-if-changed={}", script.display());
    println!("cargo:rerun-if-env-changed=BLOOD");
    let built = Command::new("/bin/bash")
        .arg(&script)
        .arg(&helper)
        .output()
        .expect("bash runs");
    assert!(
        built.status.success(),
        "the helper did not build:\n{}{}",
        String::from_utf8_lossy(&built.stdout),
        String::from_utf8_lossy(&built.stderr)
    );
    println!("cargo:rustc-env=DOCTORED_MCP={}", helper.display());
}
