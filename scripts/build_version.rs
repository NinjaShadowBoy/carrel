//! Derive a development version without editing manifests, tags or the checkout.
use std::{path::Path, process::Command};

fn git(args: &[&str]) -> Option<String> {
    let output = Command::new("git").args(args).output().ok()?;
    output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

fn watch_git_path(name: &str) {
    if let Some(path) = git(&["rev-parse", "--git-path", name])
        && Path::new(&path).exists()
    {
        println!("cargo:rerun-if-changed={path}");
    }
}

pub fn metadata(base: &str, notes: bool) -> (String, String) {
    let release = || (base.to_owned(), String::new());
    if !Path::new(".git").exists() {
        return release();
    }
    watch_git_path("HEAD");
    watch_git_path("packed-refs");
    watch_git_path("refs/tags");
    if let Some(branch) = git(&["symbolic-ref", "-q", "HEAD"]) {
        watch_git_path(&branch);
    }
    let Some(head) = git(&["rev-parse", "--short=12", "HEAD"]) else {
        return release();
    };
    let tag = format!("v{base}");
    let tagged = git(&[
        "rev-parse",
        "--verify",
        &format!("refs/tags/{tag}^{{commit}}"),
    ]);
    if tagged.as_ref().is_some_and(|id| id.starts_with(&head)) {
        return release();
    }
    let version = format!("{base}+git.{head}");
    if !notes {
        return (version, String::new());
    }
    let range = tagged.map_or_else(|| "HEAD".to_owned(), |id| format!("{id}..HEAD"));
    let subjects = git(&["log", "--no-merges", "-30", "--format=%s", &range]).unwrap_or_default();
    let mut changes = format!("## {version}\n\n");
    for subject in subjects.lines() {
        changes.push_str("- ");
        for c in subject.chars() {
            if c.is_ascii_punctuation() {
                changes.push('\\');
            }
            changes.push(c);
        }
        changes.push('\n');
    }
    (version, changes)
}
