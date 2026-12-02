// Embeds the app icon and version information into BaroWeather.exe.
fn main() {
    println!("cargo:rerun-if-changed=assets/app.rc");
    println!("cargo:rerun-if-changed=assets/app.ico");
    let version = env!("CARGO_PKG_VERSION");
    let parts: Vec<&str> = version.split('.').collect();
    let comma = format!("{},{},{},0", parts[0], parts[1], parts[2]);
    embed_resource::compile(
        "assets/app.rc",
        [format!("BW_VERSION_STR=\\\"{version}\\\""), format!("BW_VERSION_NUM={comma}")],
    )
    .manifest_optional()
    .unwrap();
}
