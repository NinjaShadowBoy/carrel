//! Per-job prompt construction, execution, tutor diagram post-processing, and grading.

use super::digest::classify_context_value;
use super::failover::{add_usage, add_usage_maps, apply_reply, clip};
use super::provider::ProviderReply;
use super::queue::JobRuntime;
use super::store::{Job, JobLogEntry, JobResult, handoff_note, now_iso, param_str};
use crate::agent;
use crate::config::Config;
use crate::{digest, exam, fsutil, icons, materials, model, timeutil, tutor};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

pub(super) const MAX_LOG_TEXT_CHARS: usize = 4000;
pub(super) const MAX_OUTPUT_CHARS: usize = 64 * 1024;
pub(super) const FIGURE_BATCH: usize = 12;
pub(super) const FIGURE_DPI: i32 = 100;
pub(super) const MAX_PEEK_FILES: usize = 20;
pub(super) const PEEK_BYTES: usize = 500;
pub(super) const MAX_GRADE_SOURCE_BYTES: usize = 32_000;

pub(super) const REPAIR_NOTE: &str = concat!(
    "\n\n# Repair\n\n",
    "Finish the existing lesson in place: keep what is correct, fix what is broken and complete ",
    "the rest. Do not start over.\n"
);

pub(super) const PARTIAL_NOTE: &str = concat!(
    "\n\n# Earlier attempt\n\n",
    "Another AI started this task and stopped partway because it ran out of usage. ",
    "Some study files may already hold part of the work: check them, keep what is correct ",
    "and complete the rest instead of starting over.\n"
);

pub(super) const SINGLE_CALL_NOTE: &str = concat!(
    "\n# No tools\n\n",
    "This task runs in one call: you have no tools and need none. Everything you need is in ",
    "this prompt. Do not try to open, search or write files; answer with the output asked for.\n"
);

pub(super) const CODEX_GRADE_NOTE: &str = concat!(
    "# Output encoding\n\n",
    "The output schema encodes the result for strict structured output:\n",
    "`answers` and `items` are arrays whose entries carry the item number in `n` (a string), ",
    "`choice` is a JSON-encoded string (for example \"1\", \"[0,2]\" or \"[true,false]\"; ",
    "\"\" when there is no closed answer), and `contest_resolution` is \"\" when the item was ",
    "not contested."
);

/// Default placeholder-free prompt per supported job kind across all 14 kinds
/// (the 12 `model::JOB_TYPES` plus `icon.generate` and `text.polish`).
pub fn prompt_for(kind: &str) -> Option<&'static str> {
    match kind {
        "course.plan" => Some(
            "Plan the course syllabus (`study/syllabus.json`) and initial outline from the course material.",
        ),
        "lesson.create" => Some(
            "Write the requested lesson from the course material, or finish the existing lesson in place when this is a repair. Return the lesson content and list the study files you changed.",
        ),
        "lesson.translate" => Some(
            "Translate the requested lesson cleanly into the target language while preserving diagrams, sources and formatting.",
        ),
        "thread.answer" => Some(
            "Answer the learner's question about this lesson using the lesson material. Return only the answer.",
        ),
        "diagram.redraw" => Some(
            "Redraw the requested diagram as a self-contained semantic SVG with preserved labels.",
        ),
        "bank.build" => Some(
            "Build exam questions covering the course concepts named in the task. Return the questions with their rubrics.",
        ),
        "bank.extend" => Some(
            "Extend the exam bank with additional variants targeting weak or untested concepts.",
        ),
        "exam.grade" => Some(
            "Grade this exam attempt against its rubric. Return structured grades for every item and a short summary.",
        ),
        "reference.create" => Some(
            "Write a concise reference sheet summarizing the requested topic from the course sources.",
        ),
        "resources.find" => {
            Some("Find and cite supplementary learning sources aligned with the course materials.")
        }
        "materials.digest" => Some(
            "Describe the figures and missing text from the rendered course PDF pages in structured JSON.",
        ),
        "materials.classify" => Some(
            "Classify pending course files into course, exercise, notes, work or ignore roles and return structured JSON rules.",
        ),
        "icon.generate" => Some(
            "Design a crisp, minimal monochrome 24x24 SVG icon for the course. Return only the SVG markup.",
        ),
        "text.polish" => Some(
            "Improve grammar and clarity of the draft while preserving every meaning and fact. Return only the revised text.",
        ),
        _ => None,
    }
}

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
    /// Persist the provider result on the tutor thread; events stay in `publish_changed`.
    pub(super) fn finish_thread(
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
            let norm = src.trim();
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
                if let Ok(fixed) = self.provider.run_streaming(
                    self.provider_request(job, ctx.provider, prompt_to_send, sid, continuing),
                    &mut |entry| self.push_log_entry(job, &entry.kind, &entry.text, entry.detail),
                ) {
                    add_usage(&mut reply.usage, fixed.usage);
                    add_usage_maps(&mut reply.usage_by_provider, fixed.usage_by_provider);
                    add_usage_maps(&mut reply.usage_by_model, fixed.usage_by_model);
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

    fn exam_store(&self, course_id: &str) -> Result<exam::Store, String> {
        if !fsutil::valid_name(course_id) {
            return Err("unknown course".to_owned());
        }
        let course = self
            .state
            .library()
            .course(course_id)
            .map_err(|error| error.to_string())?
            .ok_or_else(|| "unknown course".to_owned())?;
        let root_display = self.state.library_root_display();
        let course_dir = fsutil::safe_join(Path::new(&root_display), course_id)
            .map_err(|error| error.to_string())?;
        let bank_dir = course_dir.join("study").join("exam");
        Ok(exam::Store::new(
            bank_dir,
            course_id.to_owned(),
            course.primary_language,
        ))
    }

    /// Returns whether the exam bank was written, so `enqueue` can publish the
    /// extra `changed(exam)` part alongside the thread change.
    pub(super) fn run(&self, job: &mut Job) -> Result<bool, String> {
        if matches!(
            job.kind.as_str(),
            "tools.d2" | "tools.pdf" | "tools.opencode"
        ) && let Some(installer) = &self.tool_installer
        {
            let log = |msg: &str| {
                let entry = JobLogEntry {
                    t: now_iso(),
                    kind: "info".to_owned(),
                    text: clip(msg, MAX_LOG_TEXT_CHARS),
                    detail: None,
                };
                self.store.append_live_log(&job.id, entry.clone());
                self.events
                    .publish(json!({ "type": "job.log", "id": job.id, "entry": entry }));
            };
            let outcome = match job.kind.as_str() {
                "tools.d2" => installer.install_d2(&log),
                "tools.pdf" => installer.install_pdf(&log),
                "tools.opencode" => installer.install_opencode(&log),
                _ => unreachable!(),
            };
            let summary = outcome?;
            job.result = Some(JobResult {
                summary,
                changed: Vec::new(),
            });
            return Ok(false);
        }
        if matches!(job.kind.as_str(), "icon.generate" | "text.polish") {
            return self.run_single_prompt_job(job);
        }

        if job.kind == "materials.digest" {
            return self.run_materials_digest(job);
        }

        if prompt_for(&job.kind).is_none() {
            return Err(format!("unsupported job type \"{}\"", job.kind));
        }
        let course = self
            .state
            .library()
            .course(&job.course)
            .map_err(|error| format!("course lookup failed: {error}"))?
            .ok_or_else(|| "unknown course".to_owned())?;
        if course.restricted {
            return Err("restricted courses cannot run AI jobs".to_owned());
        }
        let course_dir = self
            .state
            .library()
            .course_dir(&job.course)
            .map_err(|error| format!("course lookup failed: {error}"))?
            .ok_or_else(|| "unknown course".to_owned())?;
        let study_dir = course_dir.join("study");
        let provider = self.selected_provider(job);
        let tier = job
            .tier
            .clone()
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| model::default_tier_for(&job.kind).to_owned());
        let initial_model = if job.model.is_empty() {
            Config::load()
                .settings
                .get("model")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned()
        } else {
            job.model.clone()
        };
        let initial_effort = job.effort.clone().unwrap_or_default();

        let (mut session, mut resume) = (String::new(), false);
        let mut context = BTreeMap::new();
        let mut single_no_tools = false;
        let mut grade_attempt_id = String::new();
        let mut grade_pending: Option<exam::PendingAttempt> = None;

        match job.kind.as_str() {
            "thread.answer" => {
                let lesson = param_str(&job.params, "lesson");
                let root = self.state.library_root_display();
                if let Ok(Some(thread)) = tutor::thread_context(
                    Path::new(&root),
                    &job.course,
                    lesson,
                    param_str(&job.params, "thread"),
                ) {
                    context.insert("thread".to_owned(), thread);
                }
                if let Ok((id, fresh)) =
                    tutor::tutor_session(Path::new(&root), &job.course, lesson, &provider)
                {
                    session = id;
                    resume = fresh;
                }
            }
            "materials.classify" => {
                single_no_tools = true;
            }
            "exam.grade" => {
                grade_attempt_id = param_str(&job.params, "attempt").to_owned();
                if !grade_attempt_id.is_empty()
                    && let Ok(store) = self.exam_store(&job.course)
                {
                    if !self.provider.is_offline()
                        && let Ok(attempt) = store.load_attempt(&grade_attempt_id)
                        && attempt.mode != "paper"
                        && let Ok((updated, graded)) = store.grade_locally(&grade_attempt_id)
                        && !exam::grading::has_pending(&updated)
                    {
                        job.result = Some(JobResult {
                            summary: if graded > 0 {
                                format!("Graded {graded} item(s) locally")
                            } else {
                                "Already graded".to_owned()
                            },
                            changed: Vec::new(),
                        });
                        return Ok(graded > 0);
                    }
                    if let Ok(Some(pa)) = store.pending_for(&grade_attempt_id) {
                        single_no_tools = grade_is_single(&pa);
                        grade_pending = Some(pa);
                    }
                }
            }
            _ => {}
        }

        let mut base_vars = self.build_prompt_vars(job, &course, &course_dir, &study_dir);
        if job.kind == "materials.classify" {
            base_vars.context = classify_context_value(&course_dir, course.restricted);
        } else if job.kind == "course.plan" {
            if job.params.get("update") == Some(&Value::Bool(true)) {
                let items = materials::load(&course_dir)
                    .map(|st| materials::unplanned(&st.items()))
                    .unwrap_or_default();
                base_vars.context = json!({ "new_files": items });
            }
        } else if job.kind == "exam.grade" {
            if let Some(pa) = &grade_pending {
                base_vars.context = serde_json::to_value(pa).unwrap_or(Value::Null);
                if single_no_tools && let Some(src_doc) = grade_sources(&course_dir, pa) {
                    base_vars.docs.push(src_doc);
                }
            }
        } else if job.kind == "thread.answer" && !context.is_empty() {
            base_vars.context = serde_json::to_value(&context).unwrap_or(Value::Null);
        }

        let assemble_fresh_prompt = |job_ref: &Job,
                                     step_provider: &str,
                                     attempt_idx: usize|
         -> Result<(String, String), String> {
            let mut vars = base_vars.clone();
            let mut schema = agent::prompt::schema_for(&job_ref.kind).unwrap_or_default();
            if job_ref.kind == "exam.grade" && step_provider == "codex" {
                schema = exam::CODEX_GRADE_SCHEMA.to_owned();
                vars.extra = CODEX_GRADE_NOTE.to_owned();
            }
            let mut prompt = agent::prompt::assemble(&job_ref.kind, &vars)?;
            if job_ref.kind == "thread.answer" && !context.is_empty() {
                let block = tutor::input_context(&context);
                if !prompt.contains(&block) {
                    prompt.push_str(&block);
                }
            }
            if job_ref.params.get("repair") == Some(&Value::Bool(true)) {
                prompt.push_str(REPAIR_NOTE);
            }
            let resume_of = param_str(&job_ref.params, "resume_of");
            if !resume_of.is_empty()
                && let Some(previous) = self.store.get(resume_of)
            {
                prompt.push_str(&handoff_note(&previous));
            }
            if attempt_idx > 0 {
                prompt.push_str(PARTIAL_NOTE);
            }
            if single_no_tools {
                prompt.push_str(SINGLE_CALL_NOTE);
            }
            Ok((prompt, schema))
        };

        let fresh_prompt = assemble_fresh_prompt(job, &provider, 0)?.0;
        let initial_step = model::RunStep {
            provider: provider.clone(),
            model: initial_model,
            effort: initial_effort,
        };

        let run_result =
            self.run_with_failover(job, initial_step, &tier, |job_ref, step, attempt_idx| {
                let (mut prompt, schema) =
                    assemble_fresh_prompt(job_ref, &step.provider, attempt_idx)?;
                let use_resume = attempt_idx == 0 && resume && !session.is_empty();
                if job_ref.kind == "thread.answer" && use_resume {
                    let vars = tutor::TutorVars {
                        docs: Vec::new(),
                        context: context.clone(),
                    };
                    prompt = tutor::followup_prompt(&tutor::followup_context(&vars));
                    if job_ref.params.get("repair") == Some(&Value::Bool(true)) {
                        prompt.push_str(REPAIR_NOTE);
                    }
                }
                let mut req = self.provider_request(
                    job_ref,
                    &step.provider,
                    prompt,
                    if use_resume { &session } else { "" },
                    use_resume,
                );
                if !step.model.is_empty() {
                    req.model = step.model.clone();
                }
                if !step.effort.is_empty() {
                    req.effort = Some(step.effort.clone());
                }
                req.schema = schema;
                req.no_tools = single_no_tools || step.provider == "http";
                Ok(req)
            });

        let (mut reply, used_step) = match run_result {
            Ok(pair) => pair,
            // Go defers publishChanged once the provider returns, even on error.
            Err(error) => {
                if error == "cancelled" || self.store.is_cancelled(&job.id) {
                    let finish =
                        self.finish_thread(job, Err("cancelled"), &session, resume, &provider);
                    self.publish_changed(job, &[], false);
                    finish?;
                    return Err("cancelled".to_owned());
                }
                if job.kind == "thread.answer" && resume {
                    match self.restart_tutor(job, &provider, &tier, &fresh_prompt, &error) {
                        Ok((fresh, step)) => {
                            session.clear();
                            resume = false;
                            (fresh, step)
                        }
                        Err(error) => {
                            let finish =
                                self.finish_thread(job, Err(error.as_str()), "", false, &provider);
                            self.publish_changed(job, &[], false);
                            finish?;
                            return Err(error);
                        }
                    }
                } else {
                    if job.kind == "exam.grade"
                        && !grade_attempt_id.is_empty()
                        && let Ok(store) = self.exam_store(&job.course)
                    {
                        let _ = store.mark_grading_error(
                            &grade_attempt_id,
                            &format!("grading job failed: {error}"),
                        );
                    }
                    let finish =
                        self.finish_thread(job, Err(error.as_str()), &session, resume, &provider);
                    self.publish_changed(job, &[], false);
                    finish?;
                    return Err(error);
                }
            }
        };

        let active_provider = used_step.provider.as_str();

        if job.kind == "thread.answer" && resume && reply.text.trim().is_empty() {
            let spent = std::mem::take(&mut reply);
            reply = match self.restart_tutor(
                job,
                active_provider,
                &tier,
                &fresh_prompt,
                "empty answer",
            ) {
                Ok((fresh, _)) => fresh,
                Err(error) => {
                    let finish =
                        self.finish_thread(job, Err(error.as_str()), "", false, active_provider);
                    self.publish_changed(job, &[], false);
                    finish?;
                    return Err(error);
                }
            };
            session.clear();
            resume = false;
            add_usage(&mut reply.usage, spent.usage);
            add_usage_maps(&mut reply.usage_by_provider, spent.usage_by_provider);
            add_usage_maps(&mut reply.usage_by_model, spent.usage_by_model);
        }
        apply_reply(job, &reply, &mut session, &mut resume);

        let mut exam_written = false;
        if job.kind == "thread.answer" {
            if let Some(topic) = need_request(&reply.text).map(str::to_owned) {
                self.push_log(
                    job,
                    "info",
                    &format!("The tutor asked for course pages about: {topic}"),
                );
                let mut retry_prompt = match self.state.library().course_dir(&job.course) {
                    Ok(Some(dir)) => crate::search::need_prompt(&dir, &topic),
                    _ => crate::search::no_pages_prompt(&topic),
                };
                // Go's `more`: a session continues with the short prompt; a
                // fresh run needs the original question in front of it.
                let continuing = resume && !session.is_empty();
                if !continuing {
                    retry_prompt = format!("{fresh_prompt}\n\n{retry_prompt}");
                }
                let retry = match self.provider.run_streaming(
                    self.provider_request(job, active_provider, retry_prompt, &session, continuing),
                    &mut |entry| self.push_log_entry(job, &entry.kind, &entry.text, entry.detail),
                ) {
                    Ok(retry) => retry,
                    Err(error) => {
                        let finish = self.finish_thread(
                            job,
                            Err(error.as_str()),
                            &session,
                            resume,
                            active_provider,
                        );
                        self.publish_changed(job, &[], false);
                        finish?;
                        return Err(error);
                    }
                };
                let retry_text = retry.text.clone();
                add_usage(&mut reply.usage, retry.usage);
                add_usage_maps(&mut reply.usage_by_provider, retry.usage_by_provider);
                add_usage_maps(&mut reply.usage_by_model, retry.usage_by_model);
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
                if need_again(&retry_text) {
                    let error =
                        "the tutor asked for more pages twice instead of answering".to_owned();
                    apply_reply(job, &reply, &mut session, &mut resume);
                    let finish = self.finish_thread(
                        job,
                        Err(error.as_str()),
                        &session,
                        resume,
                        active_provider,
                    );
                    self.publish_changed(job, &[], false);
                    finish?;
                    return Err(error);
                }
                reply.text = retry_text;
            }

            let (text, misconceptions) = take_misconceptions(&reply.text);
            if !misconceptions.is_empty() {
                let recorded = self.exam_store(&job.course).and_then(|store| {
                    store
                        .add_misconceptions(&misconceptions)
                        .map_err(|error| format!("recording misconceptions: {error}"))
                });
                match recorded {
                    Ok(0) => {}
                    Ok(n) => {
                        self.push_log(
                            job,
                            "info",
                            &format!("Recorded {n} misconception(s) in the exam bank"),
                        );
                        exam_written = true;
                    }
                    Err(error) => self.push_log(job, "error", &error),
                }
            }
            reply.text = text;
            if !self.provider.is_offline() {
                let render_lang = match course.primary_language.as_str() {
                    "en" | "fr" => Some(course.primary_language.as_str()),
                    _ => None,
                };
                let ctx = TutorReplyCtx {
                    study_dir: &study_dir,
                    lang: render_lang,
                    provider: active_provider,
                    fresh_prompt: &fresh_prompt,
                    session: &session,
                    resume,
                };
                self.process_tutor_diagrams(job, &ctx, &mut reply)?;
            }
        }

        let mut changed = std::mem::take(&mut reply.changed);
        let mut answer = reply.text.clone();
        let mut summary = if answer.trim().is_empty() {
            reply
                .structured
                .as_ref()
                .map(|value| value.to_string())
                .unwrap_or_default()
        } else {
            answer.clone()
        };

        if !self.provider.is_offline() {
            match job.kind.as_str() {
                "materials.classify" => {
                    if let Some(structured) = &reply.structured {
                        summary = self.apply_classify(&course_dir, &job.course, structured)?;
                        if !changed.iter().any(|p| p == "materials.json") {
                            changed.push("materials.json".to_owned());
                        }
                    } else if answer.trim().is_empty() {
                        return Err("the sorter returned no rules".to_owned());
                    }
                }
                "course.plan" => {
                    let _ = materials::mark_planned(&course_dir, None);
                    self.events.publish(json!({
                        "type": "changed",
                        "course": job.course,
                        "what": "materials",
                    }));
                }
                "exam.grade" if !grade_attempt_id.is_empty() => {
                    let store = self.exam_store(&job.course)?;
                    let fail_grade = |msg: &str| -> Result<(String, bool), String> {
                        let _ = store.mark_grading_error(&grade_attempt_id, msg);
                        self.publish_changed(job, &[], true);
                        Err(msg.to_owned())
                    };
                    let Some(raw) = &reply.structured else {
                        return fail_grade("the grader returned no structured output")
                            .map(|_| false);
                    };
                    let has_items = raw
                        .as_object()
                        .and_then(|m| m.get("items"))
                        .is_some_and(|v| !v.is_null());
                    if !has_items {
                        return fail_grade("invalid grading output: no items").map(|_| false);
                    }
                    let grade_output = match exam::from_codex_grade(raw) {
                        Ok(out) => out,
                        Err(e) => {
                            return fail_grade(&format!("invalid grading output: {e}"))
                                .map(|_| false);
                        }
                    };
                    let res = match exam::apply_grades(&store, &grade_attempt_id, &grade_output) {
                        Ok(res) => res,
                        Err(e) => {
                            return fail_grade(&format!("invalid grading output: {e}"))
                                .map(|_| false);
                        }
                    };
                    exam_written = true;
                    if !res.missing.is_empty() {
                        self.publish_changed(job, &[], true);
                        return Err(format!("the grader skipped items {:?}", res.missing));
                    }
                    if !grade_output.summary.is_empty() {
                        summary = grade_output.summary;
                        answer = summary.clone();
                    }
                }
                "bank.build" | "bank.extend" => {
                    let enabled = crate::config::Config::load()
                        .settings
                        .get("practical_runner_enabled")
                        .and_then(Value::as_bool)
                        .unwrap_or(false);
                    let bank_path = study_dir.join("exam").join("bank.json");
                    if enabled && bank_path.is_file() {
                        let report = crate::library::exam_bank::verify_bank_oracles(
                            &bank_path,
                            self.state.sandbox().as_ref(),
                        );
                        if report.checked > 0 || report.skipped > 0 {
                            self.push_log(
                                job,
                                if report.failures.is_empty() {
                                    "info"
                                } else {
                                    "error"
                                },
                                &format!(
                                    "Oracle verification: {}/{} passed, {} skipped",
                                    report.passed, report.checked, report.skipped
                                ),
                            );
                        }
                        if !report.failures.is_empty() {
                            for f in &report.failures {
                                self.push_log(
                                    job,
                                    "error",
                                    &format!("{} ({}): {}", f.variant_id, f.scope, f.reason),
                                );
                            }
                            let names: Vec<String> = report
                                .failures
                                .iter()
                                .map(|f| format!("{} ({})", f.variant_id, f.scope))
                                .collect();
                            return Err(format!(
                                "oracle verification failed for: {}",
                                names.join(", ")
                            ));
                        }
                    }
                }
                _ => {}
            }
        }

        if job.kind == "thread.answer" && summary.chars().count() > 300 {
            let truncated: String = summary.chars().take(300).collect();
            summary = format!("{truncated}…");
        }

        apply_reply(job, &reply, &mut session, &mut resume);
        self.finish_thread(job, Ok(answer.as_str()), &session, resume, active_provider)?;
        job.result = Some(JobResult {
            summary: clip(&summary, MAX_OUTPUT_CHARS),
            changed,
        });
        Ok(exam_written)
    }

    fn run_single_prompt_job(&self, job: &mut Job) -> Result<bool, String> {
        let mut course_title = String::new();
        let mut mission = String::new();
        if !job.course.is_empty() {
            if let Ok(Some(c)) = self.state.library().course(&job.course) {
                if c.restricted {
                    return Err("restricted courses cannot run AI jobs".to_owned());
                }
                course_title = c.title;
            }
            if let Ok(Some(dir)) = self.state.library().course_dir(&job.course)
                && let Ok(text) = std::fs::read_to_string(dir.join("study/mission.md"))
            {
                mission = text;
            }
        }

        let (sys_prompt, user_prompt) = match job.kind.as_str() {
            "icon.generate" => {
                let title = param_str(&job.params, "title");
                let subject_title = if title.is_empty() {
                    course_title.as_str()
                } else {
                    title
                };
                agent::prompt::build_icon_prompt(
                    subject_title,
                    param_str(&job.params, "short"),
                    param_str(&job.params, "prompt"),
                    &mission,
                )
            }
            "text.polish" => agent::prompt::build_polish_prompt(
                param_str(&job.params, "text"),
                param_str(&job.params, "kind"),
                param_str(&job.params, "lang"),
                &course_title,
            ),
            _ => unreachable!(),
        };

        let provider = self.selected_provider(job);
        let tier = job
            .tier
            .clone()
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| model::TIER_FAST.to_owned());
        let initial_step = model::RunStep {
            provider: provider.clone(),
            model: job.model.clone(),
            effort: job.effort.clone().unwrap_or_default(),
        };

        let (mut reply, _) =
            self.run_with_failover(job, initial_step, &tier, |job_ref, step, _attempt| {
                let mut req =
                    self.provider_request(job_ref, &step.provider, user_prompt.clone(), "", false);
                if !step.model.is_empty() {
                    req.model = step.model.clone();
                }
                if !step.effort.is_empty() {
                    req.effort = Some(step.effort.clone());
                }
                req.no_tools = true;
                req.system_prompt = sys_prompt.clone();
                Ok(req)
            })?;

        let mut session = String::new();
        let mut resume = false;
        apply_reply(job, &reply, &mut session, &mut resume);

        let summary = if self.provider.is_offline() {
            reply.text.clone()
        } else if job.kind == "icon.generate" {
            icons::sanitize_course_svg(&reply.text)?
        } else {
            agent::prompt::clean_polished_text(&reply.text)
        };
        let changed = std::mem::take(&mut reply.changed);
        job.result = Some(JobResult {
            summary: clip(&summary, MAX_OUTPUT_CHARS),
            changed,
        });
        Ok(false)
    }

    pub(super) fn build_prompt_vars(
        &self,
        job: &Job,
        course: &model::Course,
        course_dir: &Path,
        study_dir: &Path,
    ) -> agent::prompt::PromptVars {
        let course_json =
            std::fs::read_to_string(study_dir.join("course.json")).unwrap_or_default();
        let ui_lang = Config::load()
            .settings
            .get("ui_lang")
            .and_then(Value::as_str)
            .unwrap_or("en")
            .to_owned();
        let materials_text = if course.restricted {
            "Restricted course: the files are not listed. Read only the files the learner attached to this request."
                .to_owned()
        } else {
            materials::load(course_dir)
                .map(|st| materials::prompt_listing(&st.items()))
                .unwrap_or_else(|_| "No course files.".to_owned())
        };
        let attach = job
            .params
            .get("attach")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|v| v.as_str().filter(|s| !s.is_empty()).map(str::to_owned))
            .collect();
        let docs = model::JobKind::parse(&job.kind)
            .map(|kind| {
                agent::prompt::collect_job_docs(
                    course_dir,
                    model::PrimaryLang(&course.primary_language),
                    kind,
                    &job.params,
                )
            })
            .unwrap_or_default();
        let today = timeutil::now_iso().chars().take(10).collect();
        let carrel = std::env::current_exe()
            .map(|p| p.to_string_lossy().replace('\\', "/"))
            .unwrap_or_else(|_| "carrel".to_owned());

        agent::prompt::PromptVars {
            carrel,
            library_dir: self.state.library_root_display(),
            course_dir: course_dir.to_string_lossy().into_owned(),
            study_dir: study_dir.to_string_lossy().into_owned(),
            course_json,
            languages: course.languages.clone(),
            primary_language: course.primary_language.clone(),
            mode: course.mode.clone(),
            restricted: course.restricted,
            formats_doc: agent::prompt::formats_for_job(&job.kind),
            params: job.params.clone(),
            today,
            ui_lang,
            context: Value::Null,
            materials: materials_text,
            attach,
            docs,
            parts: Vec::new(),
            extra: String::new(),
        }
    }
}

fn grade_is_single(pa: &exam::PendingAttempt) -> bool {
    !pa.needs_transcription && pa.items.iter().all(|it| it.contest.is_none())
}

fn grade_sources(course_dir: &Path, pa: &exam::PendingAttempt) -> Option<agent::prompt::Doc> {
    let study_dir = course_dir.join("study");
    let course_base = course_dir
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or_default();
    let mut seen = HashSet::new();
    let mut out = String::new();
    for item in &pa.items {
        for raw_ref in &item.sources {
            let Some((file, from, to)) = digest::source_pages(raw_ref) else {
                continue;
            };
            let key = format!("{file}#{from}-{to}");
            if !seen.insert(key) {
                continue;
            }
            let stripped = file
                .strip_prefix(&format!("{course_base}/"))
                .unwrap_or(&file);
            for cand in [file.as_str(), stripped] {
                let text = digest::pages(&study_dir, cand, from, to);
                if !text.is_empty() {
                    if out.len() + text.len() <= MAX_GRADE_SOURCE_BYTES {
                        out.push_str(&format!("### {cand} p. {from}-{to}\n\n{text}\n\n"));
                    }
                    break;
                }
            }
        }
    }
    (!out.is_empty()).then(|| agent::prompt::Doc {
        title: "Course pages the items cite".to_owned(),
        body: out,
    })
}

pub(super) fn need_request(text: &str) -> Option<&str> {
    let trimmed = text.trim();
    if trimmed.contains('\n') {
        return None;
    }
    let topic = trimmed.strip_prefix("NEED:")?.trim();
    (!topic.is_empty()).then_some(topic)
}

/// Go's second check uses the same anchored `needRe`: a NEED line inside an
/// answer is not a fresh request.
pub(super) fn need_again(text: &str) -> bool {
    need_request(text).is_some()
}

/// Go's `takeMisconceptions`: strip whole marker lines and collect their fields.
pub(super) fn take_misconceptions(text: &str) -> (String, Vec<(String, String)>) {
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
