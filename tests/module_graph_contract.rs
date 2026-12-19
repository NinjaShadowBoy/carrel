//! The crate's top-level module graph stays acyclic
//! ([docs/engineering-guide.md](../docs/engineering-guide.md)).
//!
//! Parses `crate::<module>` references from production code (test modules are
//! skipped) and fails on any strongly connected component. `KNOWN_CYCLES` is
//! empty: the graph is acyclic. If debt ever has to be accepted temporarily,
//! add the exact SCC there with a comment and remove it as soon as possible.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

const KNOWN_CYCLES: &[&[&str]] = &[];

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            out.push(path);
        }
    }
}

fn top_module(rel: &Path) -> Option<String> {
    let first = rel.components().next()?.as_os_str().to_string_lossy();
    let name = first.trim_end_matches(".rs").to_owned();
    (!matches!(name.as_str(), "lib" | "main")).then_some(name)
}

fn module_edges() -> BTreeMap<String, BTreeSet<String>> {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    rust_files(&src, &mut files);
    let modules: BTreeSet<String> = files
        .iter()
        .filter_map(|file| file.strip_prefix(&src).ok())
        .filter_map(top_module)
        .collect();

    let mut edges: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for file in files {
        let rel = file.strip_prefix(&src).unwrap().to_path_buf();
        let Some(from) = top_module(&rel) else {
            continue;
        };
        let text = std::fs::read_to_string(&file).unwrap();
        // Production graph only: inline test modules may reach anywhere.
        let text = text.split("#[cfg(test)]").next().unwrap_or("");
        let mut rest = text;
        while let Some(index) = rest.find("crate::") {
            rest = &rest[index + "crate::".len()..];
            let name: String = rest
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                .collect();
            if !name.is_empty() && name != from && modules.contains(&name) {
                edges.entry(from.clone()).or_default().insert(name);
            }
        }
    }
    edges
}

/// Tarjan's strongly connected components.
fn strongly_connected(edges: &BTreeMap<String, BTreeSet<String>>) -> Vec<BTreeSet<String>> {
    struct State<'a> {
        edges: &'a BTreeMap<String, BTreeSet<String>>,
        index: usize,
        indices: BTreeMap<String, usize>,
        low: BTreeMap<String, usize>,
        stack: Vec<String>,
        on_stack: BTreeSet<String>,
        out: Vec<BTreeSet<String>>,
    }
    fn visit(state: &mut State<'_>, node: &str) {
        state.indices.insert(node.to_owned(), state.index);
        state.low.insert(node.to_owned(), state.index);
        state.index += 1;
        state.stack.push(node.to_owned());
        state.on_stack.insert(node.to_owned());
        if let Some(nexts) = state.edges.get(node) {
            for next in nexts {
                if !state.indices.contains_key(next) {
                    visit(state, next);
                    let low = *state.low.get(next).unwrap();
                    let current = *state.low.get(node).unwrap();
                    state.low.insert(node.to_owned(), current.min(low));
                } else if state.on_stack.contains(next) {
                    let idx = state.indices[next];
                    let current = *state.low.get(node).unwrap();
                    state.low.insert(node.to_owned(), current.min(idx));
                }
            }
        }
        if state.low[node] == state.indices[node] {
            let mut component = BTreeSet::new();
            while let Some(item) = state.stack.pop() {
                state.on_stack.remove(&item);
                component.insert(item.clone());
                if item == node {
                    break;
                }
            }
            state.out.push(component);
        }
    }
    let mut state = State {
        edges,
        index: 0,
        indices: BTreeMap::new(),
        low: BTreeMap::new(),
        stack: Vec::new(),
        on_stack: BTreeSet::new(),
        out: Vec::new(),
    };
    for node in edges.keys() {
        if !state.indices.contains_key(node) {
            visit(&mut state, node);
        }
    }
    state.out
}

#[test]
fn top_level_module_graph_has_no_new_cycles() {
    let edges = module_edges();
    assert!(
        !edges.is_empty(),
        "no `crate::` edges found; parser is broken"
    );
    let allowed: Vec<BTreeSet<String>> = KNOWN_CYCLES
        .iter()
        .map(|cycle| cycle.iter().map(|id| (*id).to_owned()).collect())
        .collect();
    let unexpected: Vec<BTreeSet<String>> = strongly_connected(&edges)
        .into_iter()
        .filter(|component| component.len() > 1 && !allowed.contains(component))
        .collect();
    assert!(
        unexpected.is_empty(),
        "new top-level module cycle(s): {unexpected:?}\nfull graph: {edges:#?}"
    );
}
