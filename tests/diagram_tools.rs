//! Draws the worked example of every guide with the real D2 and PlantUML.
//! Needs both programs, so it is run by hand:
//! `cargo test --test diagram_tools -- --ignored`

use carrel_rs::visual::{self, render};
use std::sync::Arc;

#[test]
#[ignore = "needs D2 and PlantUML installed"]
fn every_guide_example_draws_cleanly() {
    let dir = match std::env::var_os("CARREL_EXAMPLES_OUT") {
        Some(dir) => std::path::PathBuf::from(dir),
        None => tempfile::tempdir().unwrap().keep(),
    };
    std::fs::create_dir_all(&dir).unwrap();
    let assets = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets");
    let tools = carrel_rs::config::config_dir().join("tools");
    let engine = render::ProductionDiagramEngine::with_tools(
        &dir,
        Arc::new(render::SystemCommandRunner),
        render::find_native_plantuml_in(&tools).map(render::PlantUml::Native),
        assets,
        render::find_d2_in(&tools)
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default(),
    );
    let mut problems = Vec::new();
    for topic in visual::guide_engines() {
        let ext = match topic.split('/').next() {
            Some("puml") => "puml",
            Some("d2") => "d2",
            _ => continue,
        };
        let Some(text) = visual::example(topic) else {
            if topic != "puml" {
                problems.push(format!("{topic}: no example"));
            }
            continue;
        };
        let file = dir.join(format!("{}.{ext}", topic.replace('/', "-")));
        std::fs::write(&file, &text).unwrap();
        match visual::render_diagram(&engine, &file) {
            Ok(drawn) => {
                for warning in visual::analyze_svg(&drawn.svg, drawn.engine, &text).warnings {
                    // Icons are not downloaded in this test.
                    if !warning.starts_with("icon ") {
                        problems.push(format!("{topic}: {warning}"));
                    }
                }
            }
            Err(error) => problems.push(format!("{topic}: {error}")),
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}
