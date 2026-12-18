//! Injected seams for D2 diagram rendering. Defaults stay explicitly unported;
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
    fn note_render(&self, event: &RenderEvent) -> Result<(), VisualError>;
}

/// Offline default: never spawns D2 or writes render logs.
#[derive(Clone, Copy, Debug, Default)]
pub struct DefaultDiagramEngine;

impl DiagramEngine for DefaultDiagramEngine {
    fn render_d2(&self, _file: &str, _src: &[u8]) -> Result<Vec<u8>, VisualError> {
        Err(VisualError::Unported(
            "D2 engine: offline default".to_owned(),
        ))
    }

    fn note_render(&self, _event: &RenderEvent) -> Result<(), VisualError> {
        Err(VisualError::Unported(
            "render log: offline default".to_owned(),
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

    fn note_render(&self, event: &RenderEvent) -> Result<(), VisualError> {
        self.record(format!(
            "render:{}:{}:{}",
            event.engine, event.file, event.redrawn
        ));
        Ok(())
    }
}

/// Dispatch, atomic SVG write and render-log emission for `.d2` sources.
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
    let target = std::path::absolute(source)
        .map_err(|error| VisualError::Invalid(error.to_string()))?
        .with_extension("svg");
    let redrawn = target.is_file();
    let lower = name.to_ascii_lowercase();
    let (kind, svg) = if lower.ends_with(".d2") {
        let src = std::fs::read(source)?;
        ("d2", engine.render_d2(name, &src)?)
    } else {
        return Err(VisualError::Invalid(
            "unsupported diagram format (expected .d2)".to_owned(),
        ));
    };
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
        assert!(render_diagram(&engine, Path::new("a.puml")).is_err());
        assert!(engine.calls().is_empty());
    }
}
