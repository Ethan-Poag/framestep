// Embed the application icon into the Windows executable. Only does anything when the *target*
// is Windows (so Linux builds need no extra tools); on the MinGW toolchain used by
// `framestep-win-build` the `embed-resource` crate calls `x86_64-w64-mingw32-windres`.
fn main() {
    println!("cargo:rerun-if-changed=assets/windows/framestep.rc");
    println!("cargo:rerun-if-changed=assets/icons/framestep.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").map(|v| v == "windows").unwrap_or(false) {
        // `compile` fails the build if windres is missing; the icon is not worth a broken build,
        // so only warn.
        let r = embed_resource::compile("assets/windows/framestep.rc", embed_resource::NONE);
        if r.manifest_optional().is_err() {
            println!("cargo:warning=could not embed the Windows icon resource");
        }
    }
}
