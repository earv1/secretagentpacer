fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=../../packaging/windows/AppIcon.ico");

    #[cfg(windows)]
    embed_windows_resources();
}

#[cfg(windows)]
fn embed_windows_resources() {
    let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let target_env = std::env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    if target_os != "windows" || target_env != "msvc" {
        return;
    }

    let manifest_dir = std::path::PathBuf::from(
        std::env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR not set"),
    );
    let icon_path = manifest_dir.join("../../packaging/windows/AppIcon.ico");
    assert!(
        icon_path.is_file(),
        "Windows icon file not found at {}",
        icon_path.display()
    );

    let mut res = winresource::WindowsResource::new();
    res.set_icon(
        icon_path
            .to_str()
            .expect("Windows icon path must be valid UTF-8"),
    );
    res.set("ProductName", "SecretAgentPacer");
    res.set("FileDescription", "SecretAgentPacer");
    res.set("CompanyName", "earv1");
    res.set("LegalCopyright", "Copyright (c) 2026 earv1");
    res.set("OriginalFilename", "SecretAgentPacer.exe");
    res.set("InternalName", "SecretAgentPacer");

    if let Err(err) = res.compile() {
        panic!("Failed to compile Windows resources: {err}");
    }
}
