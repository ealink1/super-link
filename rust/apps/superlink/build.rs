fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        embed_windows_icon();
        println!("cargo:rerun-if-changed=windows.manifest");
        let root = std::env::var("CARGO_MANIFEST_DIR").unwrap();
        println!("cargo:rustc-link-arg-bin=superlink=/MANIFESTINPUT:{root}/windows.manifest");
        // GPUI imports TaskDialogIndirect, which is only in Common Controls v6.
        println!("cargo:rustc-link-arg-bin=superlink=/MANIFEST:EMBED");
        println!(
            "cargo:rustc-link-arg-bin=superlink=/MANIFESTDEPENDENCY:type='win32' \
             name='Microsoft.Windows.Common-Controls' version='6.0.0.0' \
             processorArchitecture='*' publicKeyToken='6595b64144ccf1df' language='*'"
        );
    }
}

// GPUI loads the first icon group (resource ID 1) for the taskbar and Alt+Tab.
fn embed_windows_icon() {
    use std::{fs, path::PathBuf};
    let image = "../../../assets/branding/superlink.png";
    println!("cargo:rerun-if-changed={image}");
    let png = fs::read(image).unwrap();
    assert_eq!(&png[16..24], &[0, 0, 1, 0, 0, 0, 1, 0]);
    let mut ico = vec![0, 0, 1, 0, 1, 0, 0, 0, 0, 0, 1, 0, 32, 0];
    ico.extend_from_slice(&(png.len() as u32).to_le_bytes());
    ico.extend_from_slice(&22u32.to_le_bytes());
    ico.extend_from_slice(&png);
    let out = PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
    let icon = out.join("superlink.ico");
    fs::write(&icon, ico).unwrap();
    let rc = out.join("superlink-icon.rc");
    fs::write(
        &rc,
        format!(
            "#pragma code_page(65001)\n1 ICON \"{}\"\n",
            icon.display().to_string().replace('\\', "/")
        ),
    )
    .unwrap();
    embed_resource::compile_for(rc, ["superlink"], embed_resource::NONE)
        .manifest_required()
        .expect("compile SuperLink icon");
}
