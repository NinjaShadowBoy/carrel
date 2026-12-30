//! Managed tool installer seam (D2, PlantUML, PDFium, OpenCode).

use crate::agent;
use crate::config::Config;
use serde_json::{Value, json};
use std::path::PathBuf;

pub trait ToolInstaller: Send + Sync {
    fn install_plantuml(&self, log: &(dyn Fn(&str) + Send + Sync)) -> Result<String, String>;
    fn install_d2(&self, log: &(dyn Fn(&str) + Send + Sync)) -> Result<String, String>;
    fn install_pdf(&self, log: &(dyn Fn(&str) + Send + Sync)) -> Result<String, String>;
    fn install_opencode(&self, log: &(dyn Fn(&str) + Send + Sync)) -> Result<String, String>;
}

#[derive(Clone, Copy, Debug, Default)]
pub struct LiveToolInstaller;

type ManagedInstallFn = fn(&dyn Fn(&str)) -> Result<PathBuf, String>;

fn install_managed_provider(
    id: &str,
    label: &str,
    install_fn: ManagedInstallFn,
    log: &(dyn Fn(&str) + Send + Sync),
) -> Result<String, String> {
    use crate::agent::detect::DetectProbe as _;

    let bin = match agent::detect::find_binary(id) {
        None => install_fn(log)?,
        Some(existing) if agent::run::is_managed(&existing) => install_fn(log)?,
        Some(existing) => {
            log(&format!(
                "Using the {label} already installed at {}",
                existing.display()
            ));
            existing
        }
    };
    if !bin.is_file() && agent::detect::find_binary(id).is_none() {
        return Err(format!(
            "{label} was installed but its executable could not be found"
        ));
    }
    agent::detect::detect(true);
    log("Checking that a free model answers");
    let check = agent::detect::RealProbe.test(id);
    if !check.ok {
        return Err(format!(
            "{label} is installed, but the free model did not answer: {}",
            check.message
        ));
    }
    log(&format!(
        "{} answered in {:.0} s",
        check.model.as_deref().unwrap_or(id),
        check.seconds
    ));
    let current = Config::load()
        .settings
        .get("provider")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    let ready = !current.is_empty()
        && agent::detect::detect(false)
            .into_iter()
            .any(|p| p.id == current && p.available);
    if current != id && !ready {
        let patch = serde_json::to_vec(&json!({ "provider": id })).map_err(|e| e.to_string())?;
        Config::update_settings(&patch).map_err(|e| e.to_string())?;
        log(&format!("Carrel now uses {label}'s free models"));
    }
    Ok("Free AI models are ready".to_owned())
}

impl ToolInstaller for LiveToolInstaller {
    fn install_plantuml(&self, log: &(dyn Fn(&str) + Send + Sync)) -> Result<String, String> {
        let progress = |msg: &str| log(msg);
        crate::visual::install_plantuml(&progress).map_err(|e| e.to_string())?;
        let info = crate::visual::detect_plantuml(true);
        Ok(format!("Installed PlantUML {}", info.jar_version))
    }

    fn install_d2(&self, log: &(dyn Fn(&str) + Send + Sync)) -> Result<String, String> {
        let progress = |msg: &str| log(msg);
        let path = crate::visual::install_d2(&progress).map_err(|e| e.to_string())?;
        let info = crate::visual::detect_d2(true);
        if info.version.is_empty() {
            Ok(format!("Installed D2 at {}", path.display()))
        } else {
            Ok(format!("Installed D2 {}", info.version))
        }
    }

    fn install_pdf(&self, log: &(dyn Fn(&str) + Send + Sync)) -> Result<String, String> {
        let progress = |msg: &str| log(msg);
        let bin = crate::pdf::install_pdf_tools(&progress).map_err(|e| e.to_string())?;
        let info = crate::pdf::detect_pdf_tool(true);
        if info.version.is_empty() {
            Ok(format!("Installed Poppler in {}", bin.display()))
        } else {
            Ok(format!("Installed Poppler {}", info.version))
        }
    }

    fn install_opencode(&self, log: &(dyn Fn(&str) + Send + Sync)) -> Result<String, String> {
        install_managed_provider(
            "opencode",
            "OpenCode",
            agent::opencode::install_opencode,
            log,
        )
    }
}
