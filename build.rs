fn main() {
    // Links against mpv/libmpv.dll.a; libmpv-2.dll must sit next to the exe at runtime.
    let dir = std::env::var("CARGO_MANIFEST_DIR").unwrap();
    println!("cargo:rustc-link-search=native={dir}/mpv");
    println!("cargo:rustc-link-lib=dylib=mpv");
    // App icon for Explorer; regenerate with `python assets/make_icon.py`.
    println!("cargo:rustc-link-arg-bins={dir}/assets/icon.o");
    println!("cargo:rerun-if-changed=assets/icon.o");
    // shortcut: mpv/libshlwapi.a is a copy of windows_x86_64_gnu's libwindows.0.52.0.a (webbrowser needs it,
    // the self-contained gnu toolchain lacks it). Crates are pinned in Cargo.lock below raw-dylib versions
    // because this PC has no assembler for dlltool; drop both hacks once a full MinGW or MSVC toolchain exists.
}
