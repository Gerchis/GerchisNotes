fn main() {
    // El manifiesto de Windows (Common Controls 6) se incrusta con el enlazador y no con
    // tauri-build, para que también lo lleven los ejecutables de los tests: sin él, los que
    // enlazan código de la ventana (como la especificación de `api.rs`) no llegan a arrancar
    // (STATUS_ENTRYPOINT_NOT_FOUND). Es el mismo manifiesto que pondría tauri-build.
    let windows = std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows")
        && std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc");
    let mut attributes = tauri_build::Attributes::new();
    if windows {
        attributes = attributes.windows_attributes(tauri_build::WindowsAttributes::new_without_app_manifest());
        let manifest = std::path::Path::new(&std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("windows-app-manifest.xml");
        println!("cargo:rerun-if-changed={}", manifest.display());
        println!("cargo:rustc-link-arg=/MANIFEST:EMBED");
        println!("cargo:rustc-link-arg=/MANIFESTINPUT:{}", manifest.display());
    }
    tauri_build::try_build(attributes).expect("tauri-build");
}
