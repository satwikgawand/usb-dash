//! Builds the page first. This also runs the iOS 9 checks, so bad page code stops the build.
use std::process::Command;

fn main() {
    for p in ["page/dash.html", "page/dash.css", "page/dash.js", "tools/build.mjs"] {
        println!("cargo:rerun-if-changed={p}");
    }
    let out = Command::new("node").arg("tools/build.mjs").output().expect("node is needed to build the page");
    if !out.status.success() {
        panic!("page build failed:\n{}", String::from_utf8_lossy(&out.stderr));
    }
}
