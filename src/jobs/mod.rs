//! Provider-backed job execution split across cohesive submodules:
//! - [`store`]: `JobStatus`, `Job`, `JobStore`, `JobExecutor`, persistence & routing
//! - [`provider`]: `ProviderCli` seam, `OfflineProvider`, `CliProvider`
//! - [`installer`]: managed tool installer seam (`ToolInstaller`, `LiveToolInstaller`)
//! - [`queue`]: `JobRuntime`, concurrency semaphores, lifecycle transitions
//! - [`failover`]: provider fallback chains, tutor session restart, usage merging
//! - `changes`: study files a job touched, from before/after snapshots
//! - [`handlers`]: prompt assembly, per-kind execution, tutor diagrams, exam grading
//! - [`digest`]: PDF digesting (`materials.digest`) and classification (`materials.classify`)
//! - [`analytics`]: `Job` -> `AnalyticsEvent` bridge (keeps `analytics` job-agnostic)

#[cfg(feature = "analytics")]
pub mod analytics;
mod changes;
pub mod digest;
pub mod failover;
pub mod handlers;
pub mod installer;
pub mod provider;
pub mod queue;
pub mod store;

pub use handlers::prompt_for;
pub use installer::{LiveToolInstaller, ToolInstaller};
pub use provider::{
    CliProvider, LogSink, OFFLINE_SUMMARY, OfflineProvider, ProviderCli, ProviderLog,
    ProviderReply, ProviderRequest, UsageSink,
};
pub use queue::{JobRuntime, PdfFactory};
pub use store::{
    ActivityDetail, ChecklistItem, InProcessExecutor, Job, JobExecutor, JobLogEntry, JobRequest,
    JobResult, JobStatus, JobStore, JobUsage, LiveJobBuffer, LiveUsage, MAX_PERSISTED_LOG_ENTRIES,
    apply_route, changed_parts, new_job_id, now_iso, param_str,
};

#[cfg(test)]
mod tests {
    use super::JobStatus;
    use super::handlers::{need_again, need_request, take_misconceptions};

    #[test]
    fn need_request_only_matches_one_trimmed_line() {
        assert_eq!(
            need_request("  NEED: validation à deux phases \n"),
            Some("validation à deux phases")
        );
        assert_eq!(need_request("The answer.\nNEED: x"), None);
        assert_eq!(need_request("NEED:"), None);
        assert_eq!(need_request("answer then NEED: x"), None);
        assert!(!need_again("Answer.\nNEED: more"));
        assert!(need_again("  NEED: more \n"));
        assert!(!need_again("A plain answer."));
    }

    #[test]
    fn misconception_lines_are_removed_and_collected() {
        let input = "2PC blocks when the coordinator fails [p. 25](source:a.pdf#page=25).\n\nMISCONCEPTION 2pc-blocking: Thinks participants can abort alone after voting yes.\n";
        let (text, misconceptions) = take_misconceptions(input);
        assert_eq!(
            text,
            "2PC blocks when the coordinator fails [p. 25](source:a.pdf#page=25)."
        );
        assert_eq!(
            misconceptions,
            vec![(
                "2pc-blocking".to_owned(),
                "Thinks participants can abort alone after voting yes.".to_owned(),
            )]
        );
    }

    #[test]
    fn only_whole_well_formed_marker_lines_count() {
        let input = concat!(
            "See MISCONCEPTION c1: inline text stays.\n",
            "MISCONCEPTION bad id: no.\n",
            "MISCONCEPTION c/1: bad id.\n",
            "MISCONCEPTION c1:\n",
            "MISCONCEPTION_c1: no separating space.\n",
            "```text\n",
            "MISCONCEPTION c1: fenced line is stripped like Go.\n",
            "```\n",
        );
        let (text, misconceptions) = take_misconceptions(input);
        assert_eq!(
            misconceptions,
            vec![(
                "c1".to_owned(),
                "fenced line is stripped like Go.".to_owned()
            )]
        );
        for kept in [
            "inline text stays",
            "bad id",
            "c/1",
            "no separating space",
            "```text",
        ] {
            assert!(text.contains(kept), "missing {kept:?} in {text:?}");
        }
        assert!(!text.contains("fenced line is stripped"));
    }

    #[test]
    fn tool_installer_runs_tools_jobs_without_provider_or_course() {
        use crate::jobs::store::JobExecutor as _;
        use std::sync::{Arc, Mutex};

        struct FakeInstaller(Mutex<Vec<String>>);
        impl super::ToolInstaller for FakeInstaller {
            fn install_plantuml(
                &self,
                log: &(dyn Fn(&str) + Send + Sync),
            ) -> Result<String, String> {
                log("Downloading PlantUML");
                self.0.lock().unwrap().push("plantuml".to_owned());
                Ok("Installed PlantUML".to_owned())
            }
            fn install_d2(&self, log: &(dyn Fn(&str) + Send + Sync)) -> Result<String, String> {
                log("Downloading D2");
                self.0.lock().unwrap().push("d2".to_owned());
                Ok("Installed D2".to_owned())
            }
            fn install_pdf(&self, log: &(dyn Fn(&str) + Send + Sync)) -> Result<String, String> {
                log("Downloading Poppler");
                self.0.lock().unwrap().push("pdf".to_owned());
                Ok("Installed Poppler".to_owned())
            }
            fn install_opencode(
                &self,
                log: &(dyn Fn(&str) + Send + Sync),
            ) -> Result<String, String> {
                log("Downloading OpenCode");
                self.0.lock().unwrap().push("opencode".to_owned());
                Ok("Free AI models are ready".to_owned())
            }
        }

        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("carrel.json"), "{}").unwrap();
        let state = crate::app::AppState::new(dir.path(), "test").unwrap();
        let store = super::JobStore::default();
        let events = Arc::new(crate::event_hub::EventHub::default());
        let installer = Arc::new(FakeInstaller(Mutex::new(Vec::new())));
        let runtime =
            super::JobRuntime::new(state, store, events, Arc::new(super::OfflineProvider))
                .with_tool_installer(installer.clone());

        for kind in ["tools.plantuml", "tools.d2", "tools.pdf", "tools.opencode"] {
            let job = super::Job::new(kind, "", "Install", serde_json::Map::new());
            let done = runtime.enqueue(job);
            assert_eq!(
                done.status,
                JobStatus::Done,
                "kind={kind} err={:?}",
                done.error
            );
            assert!(!done.log.unwrap_or_default().is_empty());
        }
        assert_eq!(
            *installer.0.lock().unwrap(),
            vec!["plantuml", "d2", "pdf", "opencode"]
        );
    }

    #[test]
    fn local_materials_digest_writes_markdown_and_index() {
        use crate::jobs::store::JobExecutor as _;
        use std::sync::Arc;

        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("carrel.json"), "{}").unwrap();
        let course = dir.path().join("C");
        std::fs::create_dir_all(course.join("study")).unwrap();
        std::fs::write(
            course.join("study").join("course.json"),
            r#"{"id":"C","title":"C","primary_language":"en"}"#,
        )
        .unwrap();
        std::fs::write(course.join("slides.pdf"), b"%PDF-1.4\nfake").unwrap();
        let state = crate::app::AppState::new(dir.path(), "test").unwrap();
        let store = super::JobStore::default();
        let events = Arc::new(crate::event_hub::EventHub::default());
        let runtime =
            super::JobRuntime::new(state, store, events, Arc::new(super::OfflineProvider))
                .with_pdf_factory(Arc::new(|_| {
                    Arc::new(crate::pdf::ScriptedPdfEngine::new().with_pages(
                        "slides.pdf",
                        vec![crate::pdf::Page {
                            n: 1,
                            text: "Distributed Systems Intro".to_owned(),
                            ..crate::pdf::Page::default()
                        }],
                    ))
                }));

        let mut params = serde_json::Map::new();
        params.insert("file".to_owned(), serde_json::json!("slides.pdf"));
        let job = super::Job::new("materials.digest", "C", "Preparing slides.pdf", params);
        let done = runtime.enqueue(job);
        assert_eq!(done.status, JobStatus::Done, "err={:?}", done.error);
        assert!(course.join("study/digest/slides.pdf.md").is_file());
        assert!(course.join("study/digest/index.json").is_file());
    }
}
