//! Local editor CLI detection without shell execution.

use serde::{Deserialize, Serialize};
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EditorKind {
    VsCode,
    Cursor,
    Zed,
    Neovim,
    Sublime,
    IntelliJ,
    PyCharm,
    WebStorm,
    Emacs,
}

impl EditorKind {
    pub const ALL: &'static [Self] = &[
        Self::VsCode,
        Self::Cursor,
        Self::Zed,
        Self::Neovim,
        Self::Sublime,
        Self::IntelliJ,
        Self::PyCharm,
        Self::WebStorm,
        Self::Emacs,
    ];

    pub const fn id(self) -> &'static str {
        match self {
            Self::VsCode => "vscode",
            Self::Cursor => "cursor",
            Self::Zed => "zed",
            Self::Neovim => "neovim",
            Self::Sublime => "sublime",
            Self::IntelliJ => "intellij",
            Self::PyCharm => "pycharm",
            Self::WebStorm => "webstorm",
            Self::Emacs => "emacs",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::VsCode => "VS Code",
            Self::Cursor => "Cursor",
            Self::Zed => "Zed",
            Self::Neovim => "Neovim",
            Self::Sublime => "Sublime Text",
            Self::IntelliJ => "IntelliJ IDEA",
            Self::PyCharm => "PyCharm",
            Self::WebStorm => "WebStorm",
            Self::Emacs => "Emacs",
        }
    }

    pub const fn is_terminal(self) -> bool {
        matches!(self, Self::Neovim)
    }

    pub const fn cli_candidates(self) -> &'static [&'static str] {
        #[cfg(windows)]
        {
            match self {
                Self::VsCode => &["code.exe", "code.cmd", "code"],
                Self::Cursor => &["cursor.exe", "cursor.cmd", "cursor"],
                Self::Zed => &["zed.exe", "zed"],
                Self::Neovim => &["nvim.exe", "nvim"],
                Self::Sublime => &["subl.exe", "subl"],
                Self::IntelliJ => &["idea64.exe", "idea.cmd", "idea"],
                Self::PyCharm => &["pycharm64.exe", "pycharm.cmd", "pycharm"],
                Self::WebStorm => &["webstorm64.exe", "webstorm.cmd", "webstorm"],
                Self::Emacs => &["emacs.exe", "emacs"],
            }
        }
        #[cfg(not(windows))]
        {
            match self {
                Self::VsCode => &["code", "code.cmd", "code.exe"],
                Self::Cursor => &["cursor", "cursor.cmd", "cursor.exe"],
                Self::Zed => &["zed", "zed.exe"],
                Self::Neovim => &["nvim", "nvim.exe"],
                Self::Sublime => &["subl", "subl.exe"],
                Self::IntelliJ => &["idea", "idea.cmd", "idea64.exe"],
                Self::PyCharm => &["pycharm", "pycharm.cmd", "pycharm64.exe"],
                Self::WebStorm => &["webstorm", "webstorm.cmd", "webstorm64.exe"],
                Self::Emacs => &["emacs", "emacs.exe"],
            }
        }
    }
}

/// Returns `true` when invoking a Windows batch wrapper (`.cmd`/`.bat`) with `arg`
/// is free of `cmd.exe` metacharacters (CVE-2024-24576 defense-in-depth).
pub fn is_safe_for_cmd_wrapper(bin: &Path, arg: &Path) -> bool {
    let is_batch = bin
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("cmd") || e.eq_ignore_ascii_case("bat"));
    if !is_batch {
        return true;
    }
    let text = arg.to_string_lossy();
    !text.chars().any(|c| {
        matches!(
            c,
            '%' | '^' | '&' | '|' | '"' | '<' | '>' | '\r' | '\n' | '\0'
        )
    })
}

/// Detected editor executable on the host `PATH`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstalledEditor {
    pub kind: EditorKind,
    pub id: String,
    pub label: String,
    pub bin: PathBuf,
    pub terminal: bool,
}

impl InstalledEditor {
    /// Return `(program, argv)` suitable for `std::process::Command::new` without shell interpolation.
    pub fn argv_for_open(&self, dir: &Path) -> (PathBuf, Vec<OsString>) {
        (self.bin.clone(), vec![dir.as_os_str().to_os_string()])
    }
}

fn is_executable_file(path: &Path) -> bool {
    let Ok(meta) = std::fs::metadata(path) else {
        return false;
    };
    if !meta.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        meta.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        path.extension().and_then(|e| e.to_str()).is_some_and(|e| {
            e.eq_ignore_ascii_case("exe")
                || e.eq_ignore_ascii_case("cmd")
                || e.eq_ignore_ascii_case("bat")
        })
    }
}

fn find_in_path_var(path_var: &OsStr, names: &[&str]) -> Option<PathBuf> {
    for dir in std::env::split_paths(path_var) {
        if dir.as_os_str().is_empty() {
            continue;
        }
        for name in names {
            let candidate = dir.join(name);
            if is_executable_file(&candidate) {
                return Some(candidate);
            }
        }
    }
    None
}

/// Probe an explicit `PATH` value deterministically (safe for offline tests).
pub fn detect_installed_editors_in_path(path_var: &OsStr) -> Vec<InstalledEditor> {
    let mut found = Vec::new();
    for &kind in EditorKind::ALL {
        if let Some(bin) = find_in_path_var(path_var, kind.cli_candidates()) {
            found.push(InstalledEditor {
                kind,
                id: kind.id().to_owned(),
                label: kind.label().to_owned(),
                bin,
                terminal: kind.is_terminal(),
            });
        }
    }
    found
}

/// Detect installed editors on the current process `PATH`.
pub fn detect_installed_editors() -> Vec<InstalledEditor> {
    match std::env::var_os("PATH") {
        Some(path_var) => detect_installed_editors_in_path(&path_var),
        None => Vec::new(),
    }
}
