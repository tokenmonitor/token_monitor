//! Embeds every gettext catalog under `common/i18n/<lang>/LC_MESSAGES/tokenmon-ui.po`
//! so the Rust side of the app can translate without reading files at runtime.

use std::fmt::Write as _;
use std::path::PathBuf;

fn main() {
    let root = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("manifest dir"))
        .join("../../i18n")
        .canonicalize()
        .expect("common/i18n exists");
    println!("cargo:rerun-if-changed={}", root.display());
    let mut langs: Vec<String> = std::fs::read_dir(&root)
        .expect("read common/i18n")
        .filter_map(Result::ok)
        .filter(|e| e.path().join("LC_MESSAGES/tokenmon-ui.po").is_file())
        .filter_map(|e| e.file_name().into_string().ok())
        .collect();
    langs.sort();
    let mut out = String::from(
        "/// `(language code, catalog source)` for every bundled language.\npub const CATALOGS: &[(&str, &str)] = &[\n",
    );
    for lang in &langs {
        let path = root.join(lang).join("LC_MESSAGES/tokenmon-ui.po");
        println!("cargo:rerun-if-changed={}", path.display());
        writeln!(
            out,
            "    ({lang:?}, include_str!({:?})),",
            path.display().to_string()
        )
        .expect("write");
    }
    out.push_str("];\n");
    let dest = PathBuf::from(std::env::var("OUT_DIR").expect("out dir")).join("catalogs.rs");
    std::fs::write(dest, out).expect("write catalogs.rs");
}
