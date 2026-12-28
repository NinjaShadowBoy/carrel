//! Which study files a job touched: the agent writes them itself, so the study
//! folder is compared before and after the run.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::time::SystemTime;

/// Size and modification time by `/`-separated path relative to `study/`.
type FileStamps = BTreeMap<String, (u64, Option<SystemTime>)>;

pub(super) struct StudySnapshot(FileStamps);

impl StudySnapshot {
    pub(super) fn take(study: &Path) -> Self {
        let mut files = BTreeMap::new();
        collect(study, "", &mut files);
        Self(files)
    }

    /// Paths added, modified or removed since `self`, sorted.
    pub(super) fn changed_since(&self, study: &Path) -> Vec<String> {
        let after = Self::take(study).0;
        let mut out: Vec<String> = after
            .iter()
            .filter(|(path, stamp)| self.0.get(*path) != Some(*stamp))
            .map(|(path, _)| path.clone())
            .chain(
                self.0
                    .keys()
                    .filter(|path| !after.contains_key(*path))
                    .cloned(),
            )
            .collect();
        out.sort();
        out
    }
}

/// Symlinks are not followed: `DirEntry::metadata` describes the link itself.
fn collect(dir: &Path, prefix: &str, out: &mut FileStamps) {
    for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        // Hidden entries are temp files, locks and backups.
        if name.starts_with('.') {
            continue;
        }
        let path = format!("{prefix}{name}");
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if meta.is_dir() {
            collect(&entry.path(), &format!("{path}/"), out);
        } else if !app_owned(&path) {
            out.insert(path, (meta.len(), meta.modified().ok()));
        }
    }
}

/// Files only the app writes. It publishes their changes itself, and the
/// learner may be reading or answering while a job runs.
fn app_owned(path: &str) -> bool {
    path == "skipped.json"
        || path.starts_with("exam/attempts/")
        || path.starts_with("exam/scans/")
        || (path.starts_with("lessons/")
            && (path.ends_with("/threads.json") || path.ends_with("/progress.json")))
}

#[cfg(test)]
mod tests {
    use super::StudySnapshot;
    use std::fs;

    #[test]
    fn finds_added_modified_and_removed_files_but_not_app_owned_ones() {
        let dir = tempfile::tempdir().unwrap();
        let study = dir.path();
        fs::create_dir_all(study.join("lessons/0001-a")).unwrap();
        fs::write(study.join("syllabus.json"), "{}").unwrap();
        fs::write(study.join("notes.md"), "same").unwrap();
        fs::write(study.join("old.md"), "old").unwrap();
        let before = StudySnapshot::take(study);
        assert!(before.changed_since(study).is_empty());

        fs::write(study.join("syllabus.json"), r#"{"modules":[]}"#).unwrap();
        fs::remove_file(study.join("old.md")).unwrap();
        fs::write(study.join("lessons/0001-a/lesson.fr.md"), "# A").unwrap();
        fs::write(study.join("lessons/0001-a/progress.json"), "{}").unwrap();
        fs::write(study.join(".x.tmp"), "").unwrap();
        assert_eq!(
            before.changed_since(study),
            ["lessons/0001-a/lesson.fr.md", "old.md", "syllabus.json"]
        );
    }
}
