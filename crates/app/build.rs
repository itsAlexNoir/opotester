//! Android: link `libpdfium.so` so that `dx` packages it into the APK's `jniLibs`.
//!
//! `dx` copies every `.so` named in the linker arguments next to the app's own library. PDFium is
//! then loaded at runtime by `pdfium-render` (see `opotester_import::pdf_text`), which finds it by
//! name because Android resolves it from the APK's native library folder.
//! Run `tools/fetch_pdfium.sh android-arm64` (and `android-x64` for the emulator) first.

use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("android") {
        return;
    }
    let dir = match std::env::var("CARGO_CFG_TARGET_ARCH").as_deref() {
        Ok("aarch64") => "android-arm64",
        Ok("x86_64") => "android-x64",
        other => {
            println!("cargo:warning=no PDFium build for Android architecture {other:?}; exam PDF import will not work");
            return;
        }
    };
    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("set by cargo"));
    let lib = manifest.join("../../third_party/pdfium").join(dir).join("lib/libpdfium.so");
    println!("cargo:rerun-if-changed={}", lib.display());
    if lib.exists() {
        println!("cargo:rustc-link-arg={}", lib.canonicalize().expect("exists").display());
    } else if std::env::var("PROFILE").as_deref() == Ok("release") {
        panic!("{} not found: run tools/fetch_pdfium.sh {dir}", lib.display());
    } else {
        println!("cargo:warning={} not found: run tools/fetch_pdfium.sh {dir}", lib.display());
    }
}
