//! HTTP download and progress seams shared by the D2 and PDF tool installers.
//!
//! Kept free of `visual`/`pdf` types so both engines can use it without
//! depending on each other.

use crate::procutil;

#[derive(Debug, thiserror::Error)]
#[error("{0}")]
pub struct DownloadError(pub String);

impl DownloadError {
    pub fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }
}

/// GitHub release lookup/download, injectable so tests never use the network.
pub trait Downloader: Send + Sync {
    fn get(&self, url: &str, accept: Option<&str>) -> Result<Vec<u8>, DownloadError>;
}

#[derive(Clone, Copy, Debug, Default)]
pub struct HttpDownloader;

impl Downloader for HttpDownloader {
    fn get(&self, url: &str, accept: Option<&str>) -> Result<Vec<u8>, DownloadError> {
        let mut response = procutil::http_get_retry(url, accept, 120)
            .map_err(|error| DownloadError::new(format!("HTTP request failed: {error}")))?;
        response
            .body_mut()
            .with_config()
            .limit(64 * 1024 * 1024)
            .read_to_vec()
            .map_err(|error| DownloadError::new(format!("HTTP body failed: {error}")))
    }
}

pub trait Progress: Send + Sync {
    fn log(&self, message: &str);
}

impl<F: Fn(&str) + Send + Sync> Progress for F {
    fn log(&self, message: &str) {
        self(message);
    }
}
