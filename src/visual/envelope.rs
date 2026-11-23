//! `.fig.json` envelope parsing and label resolution.

use super::VisualError;
use crate::fsutil;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(untagged)]
pub enum Text {
    #[default]
    Empty,
    Str(String),
    Map(BTreeMap<String, String>),
}

impl Text {
    pub fn is_empty(&self) -> bool {
        match self {
            Self::Empty => true,
            Self::Str(s) => s.is_empty(),
            Self::Map(m) => m.values().all(String::is_empty),
        }
    }

    pub fn resolve(&self, lang: &str, primary: &str) -> String {
        match self {
            Self::Empty => String::new(),
            Self::Str(s) => s.clone(),
            Self::Map(m) => m
                .get(lang)
                .or_else(|| m.get(primary))
                .or_else(|| m.values().find(|s| !s.is_empty()))
                .cloned()
                .unwrap_or_default(),
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Credit {
    #[serde(default)]
    pub asset: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub license: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Fig {
    #[serde(default)]
    pub version: i32,
    #[serde(default)]
    pub engine: String,
    #[serde(default)]
    pub title: Text,
    #[serde(default)]
    pub labels: BTreeMap<String, Text>,
    #[serde(default)]
    pub terms: BTreeMap<String, String>,
    #[serde(default)]
    pub credits: Vec<Credit>,
    #[serde(default)]
    pub spec: serde_json::Value,
}

pub fn parse_fig(data: &[u8]) -> Result<Fig, VisualError> {
    let data = data.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(data);
    let mut fig: Fig = serde_json::from_slice(data)
        .map_err(|e| VisualError::Invalid(format!("invalid JSON: {e}")))?;
    if fig.version != 1 {
        return Err(VisualError::Invalid(format!(
            "version must be 1 (got {})",
            fig.version
        )));
    }
    fig.engine = fig.engine.trim().to_ascii_lowercase();
    if fig.engine.is_empty() {
        return Err(VisualError::Invalid("engine is required".to_owned()));
    }
    if fig.spec.is_null() {
        return Err(VisualError::Invalid("spec is required".to_owned()));
    }
    Ok(fig)
}

pub fn strip_ext(name: &str) -> String {
    let mut out = name.replace('\\', "/");
    if let Some(rest) = out.strip_prefix("diagrams/") {
        out = rest.to_owned();
    }
    for ext in [".fig.json", ".d2", ".puml", ".svg"] {
        if out.to_ascii_lowercase().ends_with(ext) {
            out.truncate(out.len() - ext.len());
            break;
        }
    }
    out
}

pub fn find_source(dir: &Path, base: &str) -> Result<Option<(PathBuf, String)>, VisualError> {
    for ext in [".d2", ".fig.json", ".puml"] {
        let candidate = format!("{}{}", strip_ext(base), ext);
        fsutil::check_rel(&candidate)?;
        let path = fsutil::safe_join(dir, &candidate)?;
        if path.is_file() {
            return Ok(Some((path, ext.to_owned())));
        }
    }
    Ok(None)
}

pub fn resolve_label(fig: &Fig, id: &str, inline: &Text, lang: &str) -> String {
    if let Some(text) = fig.labels.get(id)
        && !text.is_empty()
    {
        return text.resolve(lang, "en");
    }
    if !inline.is_empty() {
        return inline.resolve(lang, "en");
    }
    id.to_owned()
}

pub fn term_for(fig: &Fig, id: &str, inline: &str) -> String {
    if !inline.is_empty() {
        return inline.to_owned();
    }
    fig.terms.get(id).cloned().unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn envelope_validation_and_text() {
        let fig =
            parse_fig(br#"{"version":1,"engine":" CROP ","title":{"en":"T"},"spec":{}}"#).unwrap();
        assert_eq!(fig.engine, "crop");
        assert_eq!(fig.title.resolve("fr", "en"), "T");
        assert!(parse_fig(br#"{"version":2,"engine":"crop","spec":{}}"#).is_err());
        assert!(parse_fig(br#"{"version":1,"engine":"crop"}"#).is_err());
        assert_eq!(strip_ext("diagrams/a.fig.json"), "a");
    }
}
