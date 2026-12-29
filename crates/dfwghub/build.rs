//! Ressources Windows de DFWGHub : icône de l'exécutable et informations de version.
fn main() {
    println!("cargo:rerun-if-changed=assets/dfwghub.ico");
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-env-changed=DFWGHUB_BUILD_ID");
    if std::env::var_os("CARGO_CFG_WINDOWS").is_none() {
        return;
    }
    // GPUI debug frames can exceed Windows' default 1 MB main-thread stack.
    println!("cargo:rustc-link-arg-bins=/STACK:4194304");
    let version = std::env::var("CARGO_PKG_VERSION").unwrap_or_else(|_| "0.0.0".to_string());
    let mut parts = version
        .split('.')
        .map(|part| part.parse::<u64>().unwrap_or(0) & 0xFFFF);
    let major = parts.next().unwrap_or(0);
    let minor = parts.next().unwrap_or(0);
    let patch = parts.next().unwrap_or(0);
    let packed = (major << 48) | (minor << 32) | (patch << 16);

    let mut resource = winresource::WindowsResource::new();
    resource.set_icon("assets\\dfwghub.ico");
    resource.set("ProductName", "DFWGHub");
    resource.set("FileDescription", "DFWGHub - pilote Logitech HID++ 2.0");
    resource.set("CompanyName", "DFWGHub contributors");
    resource.set("LegalCopyright", "MIT - (c) DFWGHub contributors");
    resource.set("OriginalFilename", "DFWGHub.exe");
    resource.set("InternalName", "DFWGHub");
    resource.set("ProductVersion", &version);
    resource.set_version_info(winresource::VersionInfo::FILEVERSION, packed);
    resource.set_version_info(winresource::VersionInfo::PRODUCTVERSION, packed);
    if let Err(error) = resource.compile() {
        panic!("compilation des ressources Windows impossible : {error}");
    }
}
