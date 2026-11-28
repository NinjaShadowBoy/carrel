//! Multipart upload helpers shared by the package and exam-scan routes.
//!
//! Large file parts spill to owner-only temp files through an injectable seam
//! so the spill decision and cleanup stay observable in offline tests.

// Test-only seams are compiled into the binary but exercised by contract tests.
#![allow(dead_code)]

use super::ApiError;
use axum::{
    extract::{
        Extension,
        multipart::{Field, MultipartError},
    },
    http::StatusCode,
};
use serde::Serialize;
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, AtomicUsize, Ordering},
    },
};

/// Streaming reader over a [`PartData`]: reads in-memory parts via a cursor and
/// disk-spilled parts straight from the temp file without reloading into RAM.
pub enum PartReader {
    Memory(io::Cursor<Vec<u8>>),
    Disk(File),
}

impl io::Read for PartReader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        match self {
            Self::Memory(cursor) => cursor.read(buf),
            Self::Disk(file) => file.read(buf),
        }
    }
}

impl io::Seek for PartReader {
    fn seek(&mut self, pos: io::SeekFrom) -> io::Result<u64> {
        match self {
            Self::Memory(cursor) => cursor.seek(pos),
            Self::Disk(file) => file.seek(pos),
        }
    }
}

/// A file part: kept in memory below the threshold, otherwise on disk.
#[derive(Debug)]
pub enum PartData {
    Memory(Vec<u8>),
    Disk(SpilledPart),
}

impl PartData {
    /// Open a `Read + Seek` handle for this part without loading spilled disk data into RAM.
    pub fn into_reader(self) -> Result<PartReader, ApiError> {
        match self {
            Self::Memory(bytes) => Ok(PartReader::Memory(io::Cursor::new(bytes))),
            Self::Disk(part) => File::open(&part.path)
                .map(PartReader::Disk)
                .map_err(|error| ApiError::BadRequest(format!("bad upload: {error}"))),
        }
    }

    /// Read a spilled part back, mapping IO failures to the API error model.
    pub fn into_bytes(self) -> Result<Vec<u8>, ApiError> {
        match self {
            Self::Memory(bytes) => Ok(bytes),
            Self::Disk(part) => fs::read(&part.path)
                .map_err(|error| ApiError::BadRequest(format!("bad upload: {error}"))),
        }
    }
}

/// An on-disk part, removed when its spiller is dropped.
#[derive(Debug)]
pub struct SpilledPart {
    pub path: PathBuf,
    pub len: usize,
}

/// Injection seam for multipart spilling.
pub trait UploadSpill: Send + Sync {
    fn begin(&self, field: &str, threshold: usize) -> SpillPart<'_>;
    fn create(&self, field: &str) -> io::Result<SpilledPart>;
    fn record(&self, _field: &str, _bytes: &[u8], _spilled: bool) {}
    fn wants_bytes(&self) -> bool {
        false
    }
}

/// Accumulates one part; crosses to disk as soon as the threshold is passed.
pub struct SpillPart<'a> {
    spill: &'a dyn UploadSpill,
    field: String,
    threshold: usize,
    forced: bool,
    memory: Vec<u8>,
    disk: Option<SpilledPart>,
    file: Option<File>,
}

impl SpillPart<'_> {
    pub fn len(&self) -> usize {
        self.disk
            .as_ref()
            .map_or(self.memory.len(), |part| part.len)
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn push(&mut self, chunk: &[u8]) -> io::Result<()> {
        if self.file.is_none() && (self.forced || self.memory.len() + chunk.len() > self.threshold)
        {
            let mut part = self.spill.create(&self.field)?;
            let mut file = OpenOptions::new()
                .create(true)
                .append(true)
                .open(&part.path)?;
            file.write_all(&self.memory)?;
            part.len = self.memory.len();
            self.memory.clear();
            self.file = Some(file);
            self.disk = Some(part);
        }
        if let Some(file) = &mut self.file {
            file.write_all(chunk)?;
            if let Some(part) = &mut self.disk {
                part.len += chunk.len();
            }
        } else {
            self.memory.extend_from_slice(chunk);
        }
        Ok(())
    }

    pub fn finish(&mut self) -> io::Result<PartData> {
        if let Some(file) = self.file.take() {
            file.sync_all()?;
        }
        let spilled = self.disk.is_some();
        if self.spill.wants_bytes() {
            if let Some(part) = self.disk.as_ref() {
                let bytes = fs::read(&part.path)?;
                self.spill.record(&self.field, &bytes, spilled);
            } else {
                self.spill.record(&self.field, &self.memory, spilled);
            }
        } else {
            self.spill.record(&self.field, &[], spilled);
        }
        if let Some(part) = self.disk.take() {
            Ok(PartData::Disk(part))
        } else {
            Ok(PartData::Memory(std::mem::take(&mut self.memory)))
        }
    }
}

/// Owner-only temp files for one request, cleaned up with the spiller.
pub struct TempUploadSpill {
    dir: PathBuf,
    files: Mutex<Vec<PathBuf>>,
    instance: u64,
    counter: AtomicU64,
}

static SPILL_INSTANCE: AtomicU64 = AtomicU64::new(0);

impl TempUploadSpill {
    pub fn new(dir: impl AsRef<Path>) -> Self {
        Self {
            dir: dir.as_ref().to_path_buf(),
            files: Mutex::new(Vec::new()),
            instance: SPILL_INSTANCE.fetch_add(1, Ordering::Relaxed),
            counter: AtomicU64::new(0),
        }
    }
}

impl UploadSpill for TempUploadSpill {
    fn begin(&self, field: &str, threshold: usize) -> SpillPart<'_> {
        SpillPart {
            spill: self,
            field: field.to_owned(),
            threshold,
            forced: false,
            memory: Vec::new(),
            disk: None,
            file: None,
        }
    }

    fn create(&self, field: &str) -> io::Result<SpilledPart> {
        let stem: String = field
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
            .collect();
        let name = format!(
            "carrel-upload-{}-{}-{}-{stem}",
            std::process::id(),
            self.instance,
            self.counter.fetch_add(1, Ordering::Relaxed)
        );
        let path = self.dir.join(name);
        {
            let mut files = self.files.lock().unwrap_or_else(|e| e.into_inner());
            files.push(path.clone());
        }
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        options.open(&path)?;
        Ok(SpilledPart { path, len: 0 })
    }
}

impl Drop for TempUploadSpill {
    fn drop(&mut self) {
        let files = self.files.lock().unwrap_or_else(|e| e.into_inner());
        for path in files.iter() {
            let _ = fs::remove_file(path);
        }
    }
}

/// What the scripted seam recorded for one part.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct RecordedPart {
    pub field: String,
    pub spilled: bool,
    pub bytes: Vec<u8>,
}

/// Records every part and can force spilling; delegates real files to a temp spiller.
pub struct ScriptedSpill {
    inner: TempUploadSpill,
    records: Mutex<Vec<RecordedPart>>,
    forced: bool,
}

impl Default for ScriptedSpill {
    fn default() -> Self {
        Self {
            inner: TempUploadSpill::new(std::env::temp_dir()),
            records: Mutex::new(Vec::new()),
            forced: false,
        }
    }
}

impl ScriptedSpill {
    pub fn forcing(forced: bool) -> Self {
        Self {
            forced,
            ..Self::default()
        }
    }

    pub fn recorded(&self) -> Vec<RecordedPart> {
        self.records
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }
}

impl UploadSpill for ScriptedSpill {
    fn begin(&self, field: &str, threshold: usize) -> SpillPart<'_> {
        SpillPart {
            spill: self,
            field: field.to_owned(),
            threshold,
            forced: self.forced,
            memory: Vec::new(),
            disk: None,
            file: None,
        }
    }

    fn create(&self, field: &str) -> io::Result<SpilledPart> {
        self.inner.create(field)
    }

    fn record(&self, field: &str, bytes: &[u8], spilled: bool) {
        self.records
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(RecordedPart {
                field: field.to_owned(),
                spilled,
                bytes: bytes.to_vec(),
            });
    }

    fn wants_bytes(&self) -> bool {
        true
    }
}

/// Shared in-memory allowance across the parts of one request.
#[derive(Debug)]
pub struct SpillBudget {
    remaining: AtomicUsize,
}

impl SpillBudget {
    pub fn new(bytes: usize) -> Self {
        Self {
            remaining: AtomicUsize::new(bytes),
        }
    }

    fn allowance(&self, threshold: usize) -> usize {
        threshold.min(self.remaining.load(Ordering::Relaxed))
    }

    fn consume(&self, bytes: usize) {
        self.remaining
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |left| {
                Some(left.saturating_sub(bytes))
            })
            .ok();
    }
}

/// Default to real owner-only temp files when no test seam is injected.
pub fn from_extension(spill: Option<Extension<Arc<dyn UploadSpill>>>) -> Arc<dyn UploadSpill> {
    spill
        .map(|Extension(spill)| spill)
        .unwrap_or_else(|| Arc::new(TempUploadSpill::new(std::env::temp_dir())))
}

fn multipart_error(err: MultipartError) -> ApiError {
    if err.status() == StatusCode::PAYLOAD_TOO_LARGE {
        ApiError::TooLarge("the upload is larger than the route limit".to_owned())
    } else {
        ApiError::BadRequest(format!("bad upload: {err}"))
    }
}

pub fn scan_multipart_error(err: MultipartError) -> ApiError {
    multipart_error(err)
}

pub fn package_multipart_error(err: MultipartError) -> ApiError {
    multipart_error(err)
}

async fn read_into<'a, 'b>(
    mut field: Field<'a>,
    threshold: usize,
    spill: &'b dyn UploadSpill,
    map_err: fn(MultipartError) -> ApiError,
) -> Result<SpillPart<'b>, ApiError> {
    let name = field.name().unwrap_or("").to_owned();
    let mut part = spill.begin(&name, threshold);
    while let Some(chunk) = field.chunk().await.map_err(map_err)? {
        part.push(&chunk).map_err(|error| {
            ApiError::BadRequest(format!("bad upload: failed to spill part: {error}"))
        })?;
    }
    Ok(part)
}

pub async fn read_part<'a>(
    field: Field<'a>,
    threshold: usize,
    spill: &dyn UploadSpill,
    map_err: fn(MultipartError) -> ApiError,
) -> Result<PartData, ApiError> {
    let mut part = read_into(field, threshold, spill, map_err).await?;
    part.finish()
        .map_err(|error| ApiError::BadRequest(format!("bad upload: failed to spill part: {error}")))
}

pub async fn read_part_with_budget<'a>(
    field: Field<'a>,
    threshold: usize,
    spill: &dyn UploadSpill,
    budget: &SpillBudget,
    map_err: fn(MultipartError) -> ApiError,
) -> Result<PartData, ApiError> {
    let allowance = budget.allowance(threshold);
    let mut part = read_into(field, allowance, spill, map_err).await?;
    budget.consume(part.len());
    part.finish()
        .map_err(|error| ApiError::BadRequest(format!("bad upload: failed to spill part: {error}")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Seek, SeekFrom};

    #[test]
    fn part_data_into_reader_reads_and_seeks_disk_and_memory_parts() {
        let dir = tempfile::tempdir().unwrap();
        let spill = TempUploadSpill::new(dir.path());

        let mut mem_part = spill.begin("small", 64);
        mem_part.push(b"hello memory").unwrap();
        let mem = mem_part.finish().unwrap();
        assert!(matches!(mem, PartData::Memory(_)));
        let mut reader = mem.into_reader().unwrap();
        reader.seek(SeekFrom::Start(6)).unwrap();
        let mut tail = String::new();
        reader.read_to_string(&mut tail).unwrap();
        assert_eq!(tail, "memory");

        let mut disk_part = spill.begin("big", 4);
        disk_part.push(b"0123456789abcdef").unwrap();
        let disk = disk_part.finish().unwrap();
        let spill_path = match &disk {
            PartData::Disk(part) => part.path.clone(),
            PartData::Memory(_) => panic!("expected spilled part"),
        };
        assert!(spill_path.is_file());
        let mut reader = disk.into_reader().unwrap();
        reader.seek(SeekFrom::Start(10)).unwrap();
        let mut tail = String::new();
        reader.read_to_string(&mut tail).unwrap();
        assert_eq!(tail, "abcdef");
        reader.seek(SeekFrom::Start(0)).unwrap();
        let mut full = Vec::new();
        reader.read_to_end(&mut full).unwrap();
        assert_eq!(full, b"0123456789abcdef");
        drop(reader);
        assert!(
            spill_path.is_file(),
            "into_reader must not delete spill file"
        );
        drop(spill);
        assert!(!spill_path.exists());
    }
}
