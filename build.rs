#[path = "scripts/build_version.rs"]
mod build_version;
use flate2::{Compression, write::GzEncoder};
use std::{
    env, fs,
    io::Write,
    path::{Path, PathBuf},
};

fn enabled(name: &str) -> bool {
    env::var_os(format!("CARGO_FEATURE_{}", name.to_ascii_uppercase())).is_some()
}

fn selected_web() -> PathBuf {
    println!("cargo:rerun-if-changed=slices.txt");
    let mut all = 0u64;
    let mut mask = 0u64;
    let mut names = std::collections::HashSet::new();
    for row in include_str!("slices.txt").lines() {
        let (index, name) = row.split_once(' ').expect("expected bit and feature");
        let bit = 1u64
            .checked_shl(index.parse().expect("expected bit"))
            .expect("bit out of range");
        assert!(
            all & bit == 0 && names.insert(name),
            "duplicate slice: {row}"
        );
        all |= bit;
        if enabled(name) {
            mask |= bit;
        }
    }
    let hex = format!("0x{mask:04x}");
    println!("cargo:rustc-env=CARREL_MASK={hex}");
    let root = if all == mask {
        PathBuf::from("web/dist")
    } else {
        PathBuf::from(format!("web/.variants/{hex}/dist"))
    };
    let stamp = fs::read_to_string(root.join("slices.txt")).unwrap_or_default();
    assert!(
        stamp.trim() == hex && root.join("index.html").is_file(),
        "Missing or mismatched UI for {hex}. Run scripts/build.sh --slices={hex} or scripts/build.ps1 -Slices {hex}."
    );
    root
}

fn files(root: &Path, dir: &Path, list: &mut Vec<String>) {
    for entry in fs::read_dir(dir).expect("asset folder").flatten() {
        let path = entry.path();
        if entry.file_name().to_string_lossy().starts_with('.') || path.is_symlink() {
            continue;
        }
        if path.is_dir() {
            files(root, &path, list);
        } else {
            list.push(
                path.strip_prefix(root)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/"),
            );
        }
    }
}

fn assets(root: &Path) -> Vec<String> {
    println!("cargo:rerun-if-changed={}", root.display());
    let mut list = Vec::new();
    files(root, root, &mut list);
    list.sort();
    list
}

fn main() {
    let root = selected_web();
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let (version, changes) =
        build_version::metadata(env!("CARGO_PKG_VERSION"), enabled("changelog"));
    println!("cargo:rustc-env=CARREL_VERSION={version}");
    if enabled("changelog") {
        println!("cargo:rerun-if-changed=CHANGELOG.md");
        let markdown = include_str!("CHANGELOG.md");
        let merged = if changes.is_empty() {
            markdown.to_owned()
        } else {
            markdown.replacen("\n## ", &format!("\n{changes}\n## "), 1)
        };
        fs::write(out.join("changelog.md"), merged).unwrap();
    }
    // One sorted table into a contiguous byte array. Gzip text once at build
    // time, and serve static slices without per-request copies.
    let mut data = Vec::new();
    let mut table = String::from("static ASSETS: &[Asset] = &[\n");
    for name in assets(&root) {
        let input = fs::read(root.join(&name)).unwrap();
        let start = data.len();
        if input.len() > 512
            && matches!(
                Path::new(&name).extension().and_then(|v| v.to_str()),
                Some("css" | "js" | "svg" | "json" | "html" | "webmanifest")
            )
        {
            let mut writer = GzEncoder::new(&mut data, Compression::default());
            writer.write_all(&input).unwrap();
            writer.finish().unwrap();
        }
        if data.len() == start || data.len() - start >= input.len() {
            data.truncate(start);
            data.extend_from_slice(&input);
        }
        table.push_str(&format!(
            "Asset {{ name:{name:?}, start:{start}, end:{}, len:{} }},\n",
            data.len(),
            input.len()
        ));
    }
    table.push_str("];\n");
    fs::write(out.join("web.bin"), data).unwrap();
    fs::write(out.join("web.rs"), table).unwrap();

    let mut agent =
        String::from("fn embedded_agent(name: &str) -> Option<&'static str> { match name {\n");
    for name in assets(Path::new("agent")) {
        if !enabled("assistant") && name.contains("app.chat.") {
            continue;
        }
        let mut text = fs::read_to_string(Path::new("agent").join(&name)).unwrap();
        if name == "lesson.create.md" {
            let (before, tail) = text.split_once("<!-- #slice anatomy -->").unwrap();
            let (instructions, after) = tail.split_once("<!-- #end anatomy -->").unwrap();
            text = [
                before,
                if enabled("anatomy") { instructions } else { "" },
                after,
            ]
            .concat();
        }
        if !enabled("analytics") && name == "app.chat.md" {
            text = text.replace("`inspect_usage`, ", "");
        }
        agent.push_str(&format!("{name:?} => Some({text:?}),\n"));
    }
    agent.push_str("_ => None, } }\n");
    fs::write(out.join("agent.rs"), agent).unwrap();
}
