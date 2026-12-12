//! Some distributions ship `libxkbcommon-x11.so.0` without the `libxkbcommon-x11.so` link that
//! `-lxkbcommon-x11` looks for (it comes with the -dev package). When that is the case, put the
//! link in OUT_DIR and add OUT_DIR to the search path, without touching the system.
use std::path::Path;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("linux") {
        return;
    }
    let dirs = ["/usr/lib/x86_64-linux-gnu", "/usr/lib64", "/usr/lib", "/usr/lib/aarch64-linux-gnu"];
    if dirs.iter().any(|d| Path::new(d).join("libxkbcommon-x11.so").exists()) {
        return;
    }
    let Some(so0) = dirs.iter().map(|d| Path::new(d).join("libxkbcommon-x11.so.0")).find(|p| p.exists()) else {
        return;
    };
    let out = std::env::var("OUT_DIR").unwrap();
    let link = Path::new(&out).join("libxkbcommon-x11.so");
    let _ = std::fs::remove_file(&link);
    std::os::unix::fs::symlink(&so0, &link).unwrap();
    println!("cargo:rustc-link-search=native={out}");
}
