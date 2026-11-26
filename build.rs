use std::env;

const REQUIRED_ASSET_DIRS: [(&str, bool); 5] = [
    ("web/dist", true),
    ("agent", false),
    ("docs", false),
    ("assets", false),
    ("atlases", false),
];

fn missing_asset(path: &str) -> ! {
    panic!(
        "missing required asset path: {path}. For web/dist (and index.html), run `bun run build` in _carrel-rs/web; agent/docs/assets/atlases must be present in the crate root."
    );
}

fn main() {
    let manifest_dir = env::var_os("CARGO_MANIFEST_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| panic!("CARGO_MANIFEST_DIR is not set"));

    for (relative_dir, needs_index) in REQUIRED_ASSET_DIRS {
        println!("cargo:rerun-if-changed={relative_dir}");
        let path = manifest_dir.join(relative_dir);
        if !path.is_dir() {
            missing_asset(relative_dir);
        }
        if needs_index && !path.join("index.html").is_file() {
            missing_asset("web/dist/index.html");
        }
    }
}
