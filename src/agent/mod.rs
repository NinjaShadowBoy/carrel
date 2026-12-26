//! Provider CLI detection, subprocess execution and stream parsing.
//!
//! Ports the narrow part of Go's `internal/agent` the Rust app needs: provider
//! setup metadata, binary discovery with a minute-long cache, a `Spec`/`Result`
//! subprocess runner, per-CLI JSONL parsers and the free-model fallback
//! helpers. Everything that would need a live account stays behind a probe
//! seam so contract tests never spawn a process.

pub mod detect;
pub mod fallback;
pub mod http;
pub mod opencode;
pub mod prompt;
#[cfg(feature = "quotas")]
pub mod quota;
pub mod run;
pub mod stream;

#[allow(unused_imports)]
pub use detect::{
    DetectProbe, OfflineProbe, ProviderInfo, ProviderSetup, RealProbe, TestOutcome, can_install,
    candidate_dirs, detect, detect_probed, find_binary, login_command, provider_name, setup,
    valid_provider,
};
#[allow(unused_imports)]
pub use fallback::{FailKind, classify, clear_pause, pause_provider, provider_paused};
#[allow(unused_imports)]
pub use run::{RealRunner, Result, Runner, Spec};
#[allow(unused_imports)]
pub use stream::{
    ActivityDetail, ChecklistItem, LiveUsage, Log, MAX_PREVIEW_BYTES, Parser, StreamResult, Usage,
    clip_bytes,
};
