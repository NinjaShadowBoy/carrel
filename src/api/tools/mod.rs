//! Wire types and provider ids mirrored from the Go reference.
//! Kept local to this route slice: no CLI detection or subprocesses here.

use serde::Serialize;

/// Go's `render.PlantUMLVersion`.
pub const PLANTUML_VERSION: &str = "1.2026.2";

/// Keys of Go's `model.DefaultTierModels`, i.e. `model.ValidProvider`.
pub const PROVIDER_IDS: &[&str] = &[
    "claude",
    "codex",
    "copilot",
    "antigravity",
    "cursor",
    "kiro",
    "cline",
    "opencode",
    "kilo",
];

/// Go's `app.ProviderTest` response shape.
#[derive(Debug, Serialize)]
pub struct ProviderTest {
    pub ok: bool,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    pub seconds: f64,
}

impl ProviderTest {
    /// Go's `TestProvider` branch when the CLI binary is absent.
    pub fn not_installed(id: &str) -> Self {
        Self {
            ok: false,
            message: format!("{} is not installed", provider_name(id)),
            model: None,
            seconds: 0.0,
        }
    }
}

pub fn valid_provider(id: &str) -> bool {
    PROVIDER_IDS.contains(&id)
}

/// Go's `agent.ProviderName`.
pub fn provider_name(id: &str) -> &str {
    match id {
        "claude" => "Claude Code",
        "codex" => "Codex",
        "antigravity" => "Antigravity",
        "copilot" => "GitHub Copilot",
        "opencode" => "OpenCode",
        "kilo" => "Kilo Code",
        "cursor" => "Cursor",
        "cline" => "Cline",
        "kiro" => "Kiro",
        _ => id,
    }
}
