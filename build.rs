use std::env;

const REQUIRED_ASSET_DIRS: [(&str, bool); 4] = [
    ("../_carrel/web/dist", true),
    ("../_carrel/agent", false),
    ("../_carrel/docs", false),
    ("../_carrel/internal/visual/atlases", false),
];

fn missing_asset(path: &str) -> ! {
    panic!(
        "missing required sibling asset path: {path}. The Rust crate needs the sibling ../_carrel checkout; for ../_carrel/web/dist (and index.html), run `bun run build` in ../_carrel/web."
    );
}

fn main() {
    let manifest_dir = env::var_os("CARGO_MANIFEST_DIR")
        .map(|path| std::path::PathBuf::from(path))
        .unwrap_or_else(|| panic!("CARGO_MANIFEST_DIR is not set"));

    for (relative_dir, needs_index) in REQUIRED_ASSET_DIRS {
        println!("cargo:rerun-if-changed={relative_dir}");
        let path = manifest_dir.join(relative_dir);
        if !path.is_dir() {
            missing_asset(relative_dir);
        }
        if needs_index && !path.join("index.html").is_file() {
            missing_asset("../_carrel/web/dist/index.html");
        }
    }
}
