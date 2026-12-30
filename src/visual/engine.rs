//! Injected seams for engine-bound diagrams. Defaults stay explicitly unported;
//! scripted doubles only serve fixture bytes and never spawn a process or write
//! a placeholder SVG.

use super::VisualError;
use crate::fsutil;
use std::{collections::HashMap, path::Path, sync::Mutex};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RenderEvent {
    pub file: String,
    pub engine: String,
    pub redrawn: bool,
}

#[derive(Clone, Debug)]
pub struct RenderOutcome {
    pub svg: Vec<u8>,
    pub engine: &'static str,
    pub redrawn: bool,
}

pub trait DiagramEngine {
    fn render_d2(&self, file: &str, src: &[u8]) -> Result<Vec<u8>, VisualError>;
    fn render_puml(&self, file: &str) -> Result<Vec<u8>, VisualError>;
    fn resolve_asset(&self, spec: &str, out_path: &Path) -> Result<(), VisualError>;
    fn note_render(&self, event: &RenderEvent) -> Result<(), VisualError>;
}

/// Production default: no D2, PlantUML, asset pack or render-log write.
#[derive(Clone, Copy, Debug, Default)]
pub struct DefaultDiagramEngine;

impl DiagramEngine for DefaultDiagramEngine {
    fn render_d2(&self, _file: &str, _src: &[u8]) -> Result<Vec<u8>, VisualError> {
        Err(VisualError::Unported(
            "D2 engine: unported in Rust port".to_owned(),
        ))
    }

    fn render_puml(&self, _file: &str) -> Result<Vec<u8>, VisualError> {
        Err(VisualError::Unported(
            "PlantUML engine: unported in Rust port".to_owned(),
        ))
    }

    fn resolve_asset(&self, _spec: &str, _out_path: &Path) -> Result<(), VisualError> {
        Err(VisualError::Unported(
            "asset resolver: unported in Rust port".to_owned(),
        ))
    }

    fn note_render(&self, _event: &RenderEvent) -> Result<(), VisualError> {
        Err(VisualError::Unported(
            "render log: unported in Rust port".to_owned(),
        ))
    }
}

/// Test-only double: maps a fixture file name to pre-baked SVG bytes.
#[derive(Debug, Default)]
pub struct ScriptedDiagramEngine {
    svgs: HashMap<String, Vec<u8>>,
    calls: Mutex<Vec<String>>,
}

impl ScriptedDiagramEngine {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_svg(mut self, file: impl Into<String>, svg: impl Into<Vec<u8>>) -> Self {
        self.svgs.insert(file.into(), svg.into());
        self
    }

    pub fn calls(&self) -> Vec<String> {
        self.calls.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    fn record(&self, call: String) {
        self.calls
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(call);
    }
}

impl DiagramEngine for ScriptedDiagramEngine {
    fn render_d2(&self, file: &str, _src: &[u8]) -> Result<Vec<u8>, VisualError> {
        self.record(format!("d2:{file}"));
        self.svgs
            .get(file)
            .cloned()
            .ok_or_else(|| VisualError::Invalid(format!("no scripted SVG for {file:?}")))
    }

    fn render_puml(&self, file: &str) -> Result<Vec<u8>, VisualError> {
        self.record(format!("puml:{file}"));
        self.svgs
            .get(file)
            .cloned()
            .ok_or_else(|| VisualError::Invalid(format!("no scripted SVG for {file:?}")))
    }

    fn resolve_asset(&self, spec: &str, out_path: &Path) -> Result<(), VisualError> {
        self.record(format!("asset:{spec}:{}", out_path.display()));
        Ok(())
    }

    fn note_render(&self, event: &RenderEvent) -> Result<(), VisualError> {
        self.record(format!(
            "render:{}:{}:{}",
            event.engine, event.file, event.redrawn
        ));
        Ok(())
    }
}

/// Dispatch, atomic SVG write and render-log emission for `.d2`/`.puml` sources.
pub fn render_diagram(
    engine: &dyn DiagramEngine,
    source: &Path,
) -> Result<RenderOutcome, VisualError> {
    let name = source
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| VisualError::Invalid("diagram source has no file name".to_owned()))?;
    if !fsutil::valid_name(name) {
        return Err(VisualError::Invalid("invalid diagram file name".to_owned()));
    }
    // Go stats the target before rendering and logs its absolute path.
    let target = std::path::absolute(source)
        .map_err(|error| VisualError::Invalid(error.to_string()))?
        .with_extension("svg");
    let redrawn = target.is_file();
    let lower = name.to_ascii_lowercase();
    let (kind, svg) = if lower.ends_with(".d2") {
        let src = std::fs::read(source)?;
        ("d2", engine.render_d2(name, &src)?)
    } else if lower.ends_with(".puml") {
        ("puml", engine.render_puml(name)?)
    } else {
        return Err(VisualError::Invalid(
            "unsupported diagram format (expected .d2 or .puml)".to_owned(),
        ));
    };
    // Go writes the stamped SVG first, then notes the render.
    super::write_svg(&target, &svg)?;
    engine.note_render(&RenderEvent {
        file: target.to_string_lossy().into_owned(),
        engine: kind.to_owned(),
        redrawn,
    })?;
    Ok(RenderOutcome {
        svg,
        engine: kind,
        redrawn,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dispatch_rejects_unknown_sources() {
        let engine = ScriptedDiagramEngine::new();
        assert!(render_diagram(&engine, Path::new("a.txt")).is_err());
        assert!(engine.calls().is_empty());
    }
}
