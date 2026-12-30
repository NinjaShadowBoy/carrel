//! Tutor answers (`thread.answer`): page requests, misconceptions, diagrams
//! and saving the result on the lesson thread.

use super::{CourseTarget, Session, absorb_usage};
use crate::jobs::failover::{apply_reply, clip};
use crate::jobs::provider::ProviderReply;
use crate::jobs::queue::JobRuntime;
use crate::jobs::store::{Job, param_str};
use crate::{fsutil, tutor};
use serde_json::json;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug)]
struct TutorReplyCtx<'a> {
    study_dir: &'a Path,
    lang: Option<&'a str>,
    provider: &'a str,
    fresh_prompt: &'a str,
    session: &'a str,
    resume: bool,
}

impl JobRuntime {
    /// Turn the raw tutor reply into the final answer. Returns whether the exam
    /// bank was written.
    pub(super) fn complete_tutor_answer(
        &self,
        job: &mut Job,
        target: &CourseTarget,
        session: &mut Session,
        reply: &mut ProviderReply,
        provider: &str,
        fresh_prompt: &str,
    ) -> Result<bool, String> {
        if let Some(topic) = need_request(&reply.text).map(str::to_owned) {
            self.answer_with_pages(job, &topic, session, reply, provider, fresh_prompt)?;
        }
        let (text, misconceptions) = take_misconceptions(&reply.text);
        let exam_written = self.record_misconceptions(job, &misconceptions);
        reply.text = text;
        if !self.provider.is_offline() {
            let lang = target.course.primary_language.as_str();
            let ctx = TutorReplyCtx {
                study_dir: &target.study_dir,
                lang: matches!(lang, "en" | "fr").then_some(lang),
                provider,
                fresh_prompt,
                session: &session.id,
                resume: session.resume,
            };
            self.process_tutor_diagrams(job, &ctx, reply)?;
        }
        Ok(exam_written)
    }

    /// The tutor answered `NEED: topic`: send the matching course pages and ask
    /// once more.
    fn answer_with_pages(
        &self,
        job: &mut Job,
        topic: &str,
        session: &mut Session,
        reply: &mut ProviderReply,
        provider: &str,
        fresh_prompt: &str,
    ) -> Result<(), String> {
        self.push_log(
            job,
            "info",
            &format!("The tutor asked for course pages about: {topic}"),
        );
        let mut prompt = match self.state.library().course_dir(&job.course) {
            Ok(Some(dir)) => crate::search::need_prompt(&dir, topic),
            _ => crate::search::no_pages_prompt(topic),
        };
        // A session continues with the short prompt; a fresh run needs the
        // original question in front of it.
        let continuing = session.can_resume();
        if !continuing {
            prompt = format!("{fresh_prompt}\n\n{prompt}");
        }
        let retry = self.provider.run_streaming(
            self.provider_request(job, provider, prompt, &session.id, continuing),
            &mut |entry| self.push_log_entry(job, &entry.kind, &entry.text, entry.detail),
        );
        let mut retry = match retry {
            Ok(retry) => retry,
            Err(error) => return Err(self.fail_thread(job, error, session, provider)),
        };
        absorb_usage(reply, &mut retry);
        if !retry.provider.is_empty() {
            reply.provider = retry.provider;
        }
        if !retry.model.is_empty() {
            reply.model = retry.model;
        }
        if retry.effort.is_some() {
            reply.effort = retry.effort;
        }
        if !retry.session.is_empty() {
            reply.session = retry.session;
        }
        reply.resumed |= retry.resumed;
        reply.changed.extend(retry.changed);
        if need_again(&retry.text) {
            let error = "the tutor asked for more pages twice instead of answering".to_owned();
            apply_reply(job, reply, &mut session.id, &mut session.resume);
            return Err(self.fail_thread(job, error, session, provider));
        }
        reply.text = retry.text;
        Ok(())
    }

    /// Returns whether anything was recorded. A failure is logged, not fatal:
    /// the learner still gets the answer.
    fn record_misconceptions(&self, job: &mut Job, found: &[(String, String)]) -> bool {
        if found.is_empty() {
            return false;
        }
        let recorded = self.exam_store(&job.course).and_then(|store| {
            store
                .add_misconceptions(found)
                .map_err(|error| format!("recording misconceptions: {error}"))
        });
        match recorded {
            Ok(0) => false,
            Ok(n) => {
                self.push_log(
                    job,
                    "info",
                    &format!("Recorded {n} misconception(s) in the exam bank"),
                );
                true
            }
            Err(error) => {
                self.push_log(job, "error", &error);
                false
            }
        }
    }

    /// Save a failure on the tutor thread and publish it. Returns the error the
    /// job should end with.
    pub(super) fn fail_thread(
        &self,
        job: &mut Job,
        error: String,
        session: &Session,
        provider: &str,
    ) -> String {
        let saved = self.finish_thread(
            job,
            Err(error.as_str()),
            &session.id,
            session.resume,
            provider,
        );
        self.publish_changed(job, &[], false);
        saved.err().unwrap_or(error)
    }

    /// Persist the provider result on the tutor thread; events stay in `publish_changed`.
    pub(in crate::jobs) fn finish_thread(
        &self,
        job: &Job,
        result: Result<&str, &str>,
        session: &str,
        resume: bool,
        provider: &str,
    ) -> Result<(), String> {
        if job.kind != "thread.answer" {
            return Ok(());
        }
        let lesson = param_str(&job.params, "lesson");
        let thread = param_str(&job.params, "thread");
        if lesson.is_empty() || thread.is_empty() {
            return Ok(());
        }
        let root = self.state.library_root_display();
        tutor::finish_thread_with_session(
            Path::new(&root),
            &job.course,
            lesson,
            thread,
            &job.id,
            result,
            provider,
            session,
            resume,
            self.provider.is_offline(),
        )
        .map_err(|error| error.to_string())
    }

    fn process_tutor_diagrams(
        &self,
        job: &mut Job,
        ctx: &TutorReplyCtx<'_>,
        reply: &mut ProviderReply,
    ) -> Result<(), String> {
        fn write_and_render(
            file: &Path,
            src: &str,
            render_lang: Option<&str>,
        ) -> Result<Option<PathBuf>, crate::visual::VisualError> {
            let mut norm = src.trim().to_owned();
            if file.extension().is_some_and(|ext| ext == "puml") {
                if !norm.starts_with("@start") {
                    norm = format!("@startuml\n{norm}");
                }
                if !norm.contains("@end") {
                    norm.push_str("\n@enduml");
                }
            }
            std::fs::write(file, format!("{norm}\n"))?;
            crate::visual::render_single_file(file, render_lang)
        }

        let fences = tutor::find_diagram_fences(&reply.text);
        if fences.is_empty() {
            return Ok(());
        }
        let lesson = param_str(&job.params, "lesson").to_owned();
        let tid = param_str(&job.params, "thread").to_owned();
        if lesson.is_empty() || tid.is_empty() {
            return Ok(());
        }
        let lesson_dir = fsutil::safe_join(&ctx.study_dir.join("lessons"), &lesson)
            .map_err(|e| e.to_string())?;
        let ddir = lesson_dir.join("diagrams");
        std::fs::create_dir_all(&ddir).map_err(|e| format!("create diagrams dir: {e}"))?;

        let text = std::mem::take(&mut reply.text);
        let mut repaired = false;
        let mut out = String::with_capacity(text.len());
        let mut last = 0usize;

        for fence in fences {
            out.push_str(&text[last..fence.start]);
            last = fence.end;
            let name = tutor::next_diagram_name(&ddir, &tid);
            let (ext, fence_lang, engine_label) = tutor::tutor_diagram_format(&fence.lang);
            let file_name = format!("{name}{ext}");
            let file = ddir.join(&file_name);
            let mut src = fence.src;
            let mut rendered = write_and_render(&file, &src, ctx.lang);

            if let Err(ref err) = rendered
                && !repaired
            {
                repaired = true;
                self.push_log(
                    job,
                    "info",
                    &format!(
                        "{engine_label} error, asking the tutor to fix the diagram: {}",
                        clip(&err.to_string(), 200)
                    ),
                );
                let repair_prompt = format!(
                    "{engine_label} could not render your diagram:\n\n{err}\n\nReply with the corrected diagram only, in one ```{fence_lang} block."
                );
                let (sid, continuing) = if !reply.session.is_empty() {
                    (reply.session.as_str(), true)
                } else if ctx.resume && !ctx.session.is_empty() {
                    (ctx.session, true)
                } else {
                    ("", false)
                };
                let prompt_to_send = if continuing {
                    repair_prompt
                } else {
                    format!("{}\n\n{repair_prompt}", ctx.fresh_prompt)
                };
                if let Ok(mut fixed) = self.provider.run_streaming(
                    self.provider_request(job, ctx.provider, prompt_to_send, sid, continuing),
                    &mut |entry| self.push_log_entry(job, &entry.kind, &entry.text, entry.detail),
                ) {
                    absorb_usage(reply, &mut fixed);
                    if !fixed.session.is_empty() {
                        reply.session = fixed.session;
                    }
                    reply.resumed |= fixed.resumed;
                    reply.changed.extend(fixed.changed);
                    if let Some(first) = tutor::find_diagram_fences(&fixed.text).into_iter().next()
                    {
                        src = first.src;
                        rendered = write_and_render(&file, &src, ctx.lang);
                    }
                }
            }

            match rendered {
                Ok(svg_opt) => {
                    let rel_src = format!("study/lessons/{lesson}/diagrams/{file_name}");
                    if !reply.changed.iter().any(|p| p == &rel_src) {
                        reply.changed.push(rel_src);
                    }
                    if svg_opt.is_some() {
                        let rel_svg = format!("study/lessons/{lesson}/diagrams/{name}.svg");
                        if !reply.changed.iter().any(|p| p == &rel_svg) {
                            reply.changed.push(rel_svg);
                        }
                    }
                    let (caption, kind) = tutor::tutor_diagram_meta(&fence.lang, &src);
                    let tag = json!({ "src": name, "caption": caption, "kind": kind });
                    out.push_str(&format!("```diagram\n{tag}\n```"));
                }
                Err(err) => {
                    let _ = std::fs::remove_file(&file);
                    self.push_log(
                        job,
                        "error",
                        &format!(
                            "Diagram dropped from the answer: {}",
                            clip(&err.to_string(), 300)
                        ),
                    );
                }
            }
        }
        out.push_str(&text[last..]);
        reply.text = out.trim().to_owned();
        Ok(())
    }
}

pub(in crate::jobs) fn need_request(text: &str) -> Option<&str> {
    let trimmed = text.trim();
    if trimmed.contains('\n') {
        return None;
    }
    let topic = trimmed.strip_prefix("NEED:")?.trim();
    (!topic.is_empty()).then_some(topic)
}

/// Go's second check uses the same anchored `needRe`: a NEED line inside an
/// answer is not a fresh request.
pub(in crate::jobs) fn need_again(text: &str) -> bool {
    need_request(text).is_some()
}

/// Go's `takeMisconceptions`: strip whole marker lines and collect their fields.
pub(in crate::jobs) fn take_misconceptions(text: &str) -> (String, Vec<(String, String)>) {
    let mut kept = String::with_capacity(text.len());
    let mut found = Vec::new();
    for line in text.split_inclusive('\n') {
        let body = line.strip_suffix('\n').unwrap_or(line);
        if let Some((concept, detail)) = misconception_line(body) {
            found.push((concept.to_owned(), detail.to_owned()));
        } else {
            kept.push_str(line);
        }
    }
    (kept.trim().to_owned(), found)
}

fn misconception_line(line: &str) -> Option<(&str, &str)> {
    let line = line.strip_suffix('\r').unwrap_or(line);
    let rest = line
        .trim_start_matches([' ', '\t'])
        .strip_prefix("MISCONCEPTION")?;
    if !rest
        .as_bytes()
        .first()
        .is_some_and(|byte| *byte == b' ' || *byte == b'\t')
    {
        return None;
    }
    let rest = rest.trim_start_matches([' ', '\t']);
    let colon = rest.find(':')?;
    let concept = &rest[..colon];
    if concept.is_empty()
        || !concept
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'.' | b'-'))
    {
        return None;
    }
    let detail = rest[colon + 1..].trim_matches([' ', '\t']);
    if detail.is_empty() {
        return None;
    }
    Some((concept, detail))
}
