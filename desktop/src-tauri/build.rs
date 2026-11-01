fn main() {
    // tauri-build watches tauri.conf.json but not the icons it embeds, so without this a changed
    // icon stays out of the executable until target/ is cleaned.
    println!("cargo:rerun-if-changed=icons");
    tauri_build::build()
}
