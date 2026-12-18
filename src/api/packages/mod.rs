//! Package routes: offline manifests, `.carrel` export/import and pending files.
//!
//! Exposed through `api::package_routes`; all package internals stay here.

use crate::api::ApiError;
use crate::model::{Inspected, OfflineManifest, PendingImportRequest};
use serde::Deserialize;
use std::collections::HashMap;
use std::fmt;
use std::io;
use std::path::Path;
use std::sync::{Mutex, OnceLock};

pub(crate) const FORMAT: i64 = 1;
pub(crate) const MANIFEST_NAME: &str = "carrel-package.json";
pub(crate) const MAX_BYTES: u64 = 300 << 20;
pub(crate) const MAX_ENTRIES: usize = 20_000;

pub(crate) mod export;
pub(crate) mod import;
pub(crate) mod inspect;
pub(crate) mod offline;
pub(crate) mod pending;
pub(crate) mod util;

#[derive(Debug)]
pub(crate) enum PackageError {
    BadRequest(String),
    BadPackage(String),
    NotFound(&'static str),
    Io(io::Error),
    Json(serde_json::Error),
    Zip(zip::result::ZipError),
    Fs(fsutil::FsError),
}

pub(crate) type PResult<T> = Result<T, PackageError>;

impl fmt::Display for PackageError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BadRequest(msg) => write!(f, "{msg}"),
            Self::BadPackage(msg) => write!(f, "bad package: {msg}"),
            Self::NotFound(msg) => write!(f, "{msg}"),
            Self::Io(err) => write!(f, "{err}"),
            Self::Json(err) => write!(f, "{err}"),
            Self::Zip(err) => write!(f, "zip archive: {err}"),
            Self::Fs(err) => write!(f, "{err}"),
        }
    }
}

impl std::error::Error for PackageError {}

impl From<io::Error> for PackageError {
    fn from(err: io::Error) -> Self {
        Self::Io(err)
    }
}

impl From<serde_json::Error> for PackageError {
    fn from(err: serde_json::Error) -> Self {
        Self::Json(err)
    }
}

impl From<zip::result::ZipError> for PackageError {
    fn from(err: zip::result::ZipError) -> Self {
        Self::Zip(err)
    }
}

impl From<fsutil::FsError> for PackageError {
    fn from(err: fsutil::FsError) -> Self {
        Self::Fs(err)
    }
}

impl From<PackageError> for ApiError {
    fn from(err: PackageError) -> Self {
        match err {
            PackageError::BadRequest(msg) if msg.starts_with(import::CONFLICT_PREFIX) => {
                ApiError::Conflict(msg)
            }
            PackageError::BadRequest(msg) => ApiError::BadRequest(msg),
            PackageError::BadPackage(msg) => ApiError::BadRequest(format!("bad package: {msg}")),
            PackageError::NotFound(msg) => ApiError::NotFound(msg),
            PackageError::Io(err) => ApiError::Fs(fsutil::FsError::Io(err)),
            PackageError::Json(err) => ApiError::Fs(fsutil::FsError::Json(err)),
            PackageError::Zip(err) => ApiError::BadRequest(err.to_string()),
            PackageError::Fs(err) => ApiError::Fs(err),
        }
    }
}

use crate::fsutil;

/// The active library root, as seen by the process.
pub(crate) fn root(state: &crate::app::AppState) -> &Path {
    // shortcut: package callers hold a &Path, so one root is leaked per distinct
    // library; change root() to PathBuf if switches ever become frequent.
    static ROOTS: OnceLock<Mutex<HashMap<String, &'static Path>>> = OnceLock::new();
    let roots = ROOTS.get_or_init(|| Mutex::new(HashMap::new()));
    let mut roots = roots
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let display = state.library_root_display();
    if let Some(root) = roots.get(&display) {
        return root;
    }
    let root: &'static Path = Path::new(Box::leak(display.clone().into_boxed_str()));
    roots.insert(display, root);
    root
}

#[derive(Deserialize)]
pub struct ExportQuery {
    pub(crate) kind: Option<String>,
    pub(crate) lesson: Option<String>,
}

#[derive(Deserialize)]
pub struct ImportQuery {
    pub(crate) target: Option<String>,
    pub(crate) name: Option<String>,
    pub(crate) overwrite: Option<String>,
}

/// Options from a multipart upload, read by the same names as the query.
#[derive(Default)]
pub(crate) struct FormFields {
    pub(crate) target: Option<String>,
    pub(crate) name: Option<String>,
    pub(crate) overwrite: Option<String>,
}

pub(crate) struct Input {
    pub(crate) target: Option<String>,
    pub(crate) name: Option<String>,
    pub(crate) overwrite: bool,
}

impl Input {
    /// Go's `importOptions`: a non-empty query value wins, otherwise the form.
    pub(crate) fn from_query_and_form(query: ImportQuery, form: FormFields) -> Self {
        let pick = |url: Option<String>, form: Option<String>| {
            url.filter(|value| !value.is_empty())
                .or_else(|| form.filter(|value| !value.is_empty()))
        };
        let overwrite = pick(query.overwrite, form.overwrite);
        Self {
            target: pick(query.target, form.target),
            name: pick(query.name, form.name),
            overwrite: matches!(overwrite.as_deref(), Some("1" | "true")),
        }
    }
}

pub(crate) fn offline(state: &crate::app::AppState, id: &str) -> PResult<OfflineManifest> {
    offline::offline(state, id)
}

pub(crate) fn export(
    state: &crate::app::AppState,
    id: &str,
    query: ExportQuery,
) -> PResult<(tempfile::NamedTempFile, String)> {
    export::export(
        state,
        id,
        query.kind.as_deref().unwrap_or("course"),
        query.lesson.as_deref(),
    )
}

pub(crate) fn inspect_reader<R: io::Read + io::Seek>(
    state: &crate::app::AppState,
    reader: R,
) -> PResult<Inspected> {
    inspect::inspect_reader(state, reader)
}

pub(crate) fn import_reader<R: io::Read + io::Seek>(
    state: &crate::app::AppState,
    input: Input,
    reader: R,
) -> PResult<crate::model::ImportResult> {
    import::import_reader(state, &input, reader)
}

pub(crate) fn pending(state: &crate::app::AppState) -> PResult<Vec<crate::model::PendingPackage>> {
    pending::list(state)
}

pub(crate) fn import_pending(
    state: &crate::app::AppState,
    input: PendingImportRequest,
) -> PResult<crate::model::ImportResult> {
    pending::import_pending(state, &input)
}
