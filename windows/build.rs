// Embeds the app icon and version information into BaroWeather.exe.
// The version is written straight into a generated copy of assets/app.rc instead
// of being passed as a quoted /D define: quoting differs between MSVC rc.exe and
// MinGW windres, and rc.exe rejected the escaped string.
use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-changed=assets/app.rc");
    println!("cargo:rerun-if-changed=assets/app.ico");
    let version = env!("CARGO_PKG_VERSION");
    let parts: Vec<&str> = version.split('.').collect();
    let comma = format!("{},{},{},0", parts[0], parts[1], parts[2]);

    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let icon = manifest.join("assets").join("app.ico").to_string_lossy().replace('\\', "/");
    let template = std::fs::read_to_string(manifest.join("assets").join("app.rc")).unwrap();
    let rc = template
        .replace("\"app.ico\"", &format!("\"{icon}\""))
        .replace("BW_VERSION_STR", &format!("\"{version}\""))
        .replace("BW_VERSION_NUM", &comma);
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("app.rc");
    std::fs::write(&out, rc).unwrap();

    embed_resource::compile(&out, embed_resource::NONE).manifest_optional().unwrap();
}
