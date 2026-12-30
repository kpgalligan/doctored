//! Builds the Blood half of the core (`../blood`) as a static archive and links it in, so
//! `libdoctored_core.a` carries it and the app's link line does not change.
//!
//! The compiler is `$BLOOD`, else `~/.blood/bin/blood`, else `blood` on `PATH` (Xcode's script
//! phases have a short `PATH`); `blood/package.blood` pins its version. `--rt-prefix` renames the
//! runtime's own symbols and hides the rest of the archive's.

use std::env;
use std::path::PathBuf;
use std::process::Command;

/// The app's deployment target (`project.yml`), so no object asks for a later system.
const DEPLOYMENT_TARGET: &str = "15.0";

fn compiler() -> PathBuf {
    if let Some(named) = env::var_os("BLOOD") {
        return named.into();
    }
    let installed = env::var_os("HOME").map(|home| PathBuf::from(home).join(".blood/bin/blood"));
    match installed {
        Some(path) if path.is_file() => path,
        _ => "blood".into(),
    }
}

fn main() {
    let source =
        PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").expect("cargo sets it")).join("../blood");
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("cargo sets it"));
    println!("cargo:rerun-if-changed={}", source.display());
    println!("cargo:rerun-if-env-changed=BLOOD");

    let blood = compiler();
    let built = Command::new(&blood)
        .current_dir(&source)
        .env("MACOSX_DEPLOYMENT_TARGET", DEPLOYMENT_TARGET)
        .args([
            "build",
            "doctored",
            "--emit",
            "staticlib",
            "--rt-prefix",
            "drb_rt",
            "-o",
        ])
        .arg(out.join("libdoctored_blood.a"))
        .output()
        .unwrap_or_else(|e| {
            panic!(
                "failed to run {}: {e} (install Blood, or set $BLOOD)",
                blood.display()
            )
        });
    assert!(
        built.status.success(),
        "blood build failed:\n{}{}",
        String::from_utf8_lossy(&built.stdout),
        String::from_utf8_lossy(&built.stderr)
    );
    println!("cargo:rustc-link-search=native={}", out.display());
    println!("cargo:rustc-link-lib=static=doctored_blood");
}
