use std::env;
use std::fs;
use std::path::Path;

const REQUIRED_ASSET_DIRS: [(&str, bool); 3] =
    [("web/dist", true), ("agent", false), ("docs", false)];

fn missing_asset(path: &str) -> ! {
    panic!(
        "missing required asset path: {path}. For web/dist (and index.html), run `bun run build` in _carrel-rs/web; agent/docs must be present in the crate root."
    );
}

fn emit_rerun_tree(manifest_dir: &Path, dir: &Path) {
    if let Ok(rel) = dir.strip_prefix(manifest_dir) {
        let rel_str = rel.to_string_lossy().replace('\\', "/");
        if !rel_str.is_empty() {
            println!("cargo:rerun-if-changed={rel_str}");
        }
    }
    let Ok(read_dir) = fs::read_dir(dir) else {
        return;
    };
    let mut entries = read_dir
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .collect::<Vec<_>>();
    entries.sort();
    for path in entries {
        if path.is_dir() {
            emit_rerun_tree(manifest_dir, &path);
        } else if path.is_file()
            && let Ok(rel) = path.strip_prefix(manifest_dir)
        {
            let rel_str = rel.to_string_lossy().replace('\\', "/");
            println!("cargo:rerun-if-changed={rel_str}");
        }
    }
}

fn main() {
    let manifest_dir = env::var_os("CARGO_MANIFEST_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| panic!("CARGO_MANIFEST_DIR is not set"));

    for (relative_dir, needs_index) in REQUIRED_ASSET_DIRS {
        let path = manifest_dir.join(relative_dir);
        if !path.is_dir() {
            missing_asset(relative_dir);
        }
        if needs_index && !path.join("index.html").is_file() {
            missing_asset("web/dist/index.html");
        }
        emit_rerun_tree(&manifest_dir, &path);
    }
}
