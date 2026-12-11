fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        // GPUI imports TaskDialogIndirect, which is only in Common Controls v6.
        println!("cargo:rustc-link-arg-bin=superlink=/MANIFEST:EMBED");
        println!(
            "cargo:rustc-link-arg-bin=superlink=/MANIFESTDEPENDENCY:type='win32' \
             name='Microsoft.Windows.Common-Controls' version='6.0.0.0' \
             processorArchitecture='*' publicKeyToken='6595b64144ccf1df' language='*'"
        );
    }
}
