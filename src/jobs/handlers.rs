//! Runs one job: gathers its inputs, builds the prompt, calls the provider and
//! applies the result. Tutor and exam specifics live in [`tutor`] and [`grading`].

mod grading;
mod tutor;
mod tutor_input;

pub(super) use tutor_input::TUTOR_SYSTEM_PROMPT;

use super::changes::StudySnapshot;
use super::digest::classify_context_value;
use super::failover::{add_usage, add_usage_maps, apply_reply, clip};
use super::provider::{ProviderReply, ProviderRequest};
use super::queue::JobRuntime;
use super::store::{Job, JobLogEntry, JobResult, handoff_note, now_iso, param_str};
use crate::agent::prompt::PromptVars;
use crate::config::Config;
use crate::{agent, exam, icons, materials, model, timeutil};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[cfg(test)]
pub(super) use tutor::{need_again, need_request, take_misconceptions};

pub(super) const MAX_LOG_TEXT_CHARS: usize = 4000;
pub(super) const MAX_OUTPUT_CHARS: usize = 64 * 1024;
pub(super) const FIGURE_BATCH: usize = 12;
pub(super) const FIGURE_DPI: i32 = 100;
pub(super) const MAX_PEEK_FILES: usize = 20;
pub(super) const PEEK_BYTES: usize = 500;

const REPAIR_NOTE: &str = concat!(
    "\n\n# Repair\n\n",
    "Finish the existing lesson in place: keep what is correct, fix what is broken and complete ",
    "the rest. Do not start over.\n"
);

const PARTIAL_NOTE: &str = concat!(
    "\n\n# Earlier attempt\n\n",
    "Another AI started this task and stopped partway because it ran out of usage. ",
    "Some study files may already hold part of the work: check them, keep what is correct ",
    "and complete the rest instead of starting over.\n"
);

const SINGLE_CALL_NOTE: &str = concat!(
    "\n# No tools\n\n",
    "This task runs in one call: you have no tools and need none. Everything you need is in ",
    "this prompt. Do not try to open, search or write files; answer with the output asked for.\n"
);

const CODEX_GRADE_NOTE: &str = concat!(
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

/// The course a job works on.
struct CourseTarget {
    course: model::Course,
    course_dir: PathBuf,
    study_dir: PathBuf,
}

/// The provider conversation a job continues, if any.
#[derive(Default)]
struct Session {
    id: String,
    resume: bool,
}

impl Session {
    fn can_resume(&self) -> bool {
        self.resume && !self.id.is_empty()
    }
}

/// Inputs that depend on the job kind, gathered before the first provider call.
#[derive(Default)]
struct JobInputs {
    session: Session,
    /// The tutor thread, lesson meta and earlier threads, for `thread.answer`.
    thread: BTreeMap<String, Value>,
    /// The lesson, its place in the course and its pages, for `thread.answer`.
    tutor_docs: Vec<agent::prompt::Doc>,
    /// The attempt still to be graded, for `exam.grade`.
    pending: Option<exam::PendingAttempt>,
    /// Everything fits in one prompt, so the provider runs without tools.
    single_call: bool,
}

impl JobRuntime {
    /// Returns whether the exam bank was written, so `enqueue` can publish the
    /// extra `changed(exam)` part alongside the thread change.
    pub(super) fn run(&self, job: &mut Job) -> Result<bool, String> {
        match job.kind.as_str() {
            "tools.plantuml" | "tools.d2" | "tools.pdf" | "tools.opencode"
                if self.tool_installer.is_some() =>
            {
                self.run_tool_install(job)
            }
            "icon.generate" | "text.polish" => self.run_single_prompt_job(job),
            "materials.digest" => self.run_materials_digest(job),
            kind if prompt_for(kind).is_none() => Err(format!("unsupported job type \"{kind}\"")),
            _ => self.run_tracking_changes(job),
        }
    }

    fn run_tool_install(&self, job: &mut Job) -> Result<bool, String> {
        let Some(installer) = &self.tool_installer else {
            return Err(format!("unsupported job type \"{}\"", job.kind));
        };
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
        let summary = match job.kind.as_str() {
            "tools.plantuml" => installer.install_plantuml(&log),
            "tools.d2" => installer.install_d2(&log),
            "tools.pdf" => installer.install_pdf(&log),
            _ => installer.install_opencode(&log),
        }?;
        job.result = Some(JobResult {
            summary,
            changed: Vec::new(),
        });
        Ok(false)
    }

    /// Run a course job and record the study files it touched, also when it
    /// fails: open pages refresh and a resumed run knows what was written.
    fn run_tracking_changes(&self, job: &mut Job) -> Result<bool, String> {
        let study = match self.state.library().course_dir(&job.course) {
            Ok(Some(dir)) => dir.join("study"),
            _ => return self.run_course_job(job),
        };
        let before = StudySnapshot::take(&study);
        let outcome = self.run_course_job(job);
        let touched = before.changed_since(&study);
        // A failed tutor answer already saved and published its thread.
        if touched.is_empty() || (outcome.is_err() && job.kind == "thread.answer") {
            return outcome;
        }
        // Paths the provider reported stay first: jobs running side by side
        // share the folder, and the first lesson listed is the job's own.
        let changed = &mut job.result.get_or_insert_with(JobResult::default).changed;
        for path in touched {
            if !changed.contains(&path) {
                changed.push(path);
            }
        }
        outcome
    }

    fn run_course_job(&self, job: &mut Job) -> Result<bool, String> {
        let target = self.course_target(job)?;
        let provider = self.selected_provider(job);
        let tier = job
            .tier
            .clone()
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| model::default_tier_for(&job.kind).to_owned());
        let initial_step = model::RunStep {
            provider: provider.clone(),
            model: selected_model(job),
            effort: job.effort.clone().unwrap_or_default(),
        };

        let attempt_id = if job.kind == "exam.grade" {
            param_str(&job.params, "attempt").to_owned()
        } else {
            String::new()
        };
        let mut inputs = JobInputs::default();
        if job.kind == "thread.answer" {
            self.load_thread(job, &target, &provider, &mut inputs);
        } else if job.kind == "materials.classify" {
            inputs.single_call = true;
        } else if !attempt_id.is_empty()
            && let Ok(store) = self.exam_store(&job.course)
        {
            if let Some(graded) = self.grade_without_ai(job, &store, &attempt_id) {
                return Ok(graded > 0);
            }
            if let Ok(Some(pending)) = store.pending_for(&attempt_id) {
                inputs.single_call = grading::grade_is_single(&pending);
                inputs.pending = Some(pending);
            }
        }

        let vars = self.course_prompt_vars(job, &target, &inputs);
        let fresh_prompt = self.fresh_prompt(job, &provider, 0, &vars, &inputs)?.0;
        let run = self.run_with_failover(job, initial_step, &tier, |job, step, attempt| {
            self.step_request(job, step, attempt, &vars, &inputs)
        });
        let mut session = inputs.session;
        let (mut reply, used_step) = match run {
            Ok(done) => done,
            Err(error) => {
                if !attempt_id.is_empty() && !self.was_cancelled(job, &error) {
                    self.mark_grading_failed(job, &attempt_id, &error);
                }
                self.retry_tutor_or_fail(job, error, &mut session, &provider, &tier, &fresh_prompt)?
            }
        };
        let provider = used_step.provider.as_str();
        if job.kind == "thread.answer" && session.resume && reply.text.trim().is_empty() {
            self.replace_empty_answer(
                job,
                &mut reply,
                &mut session,
                provider,
                &tier,
                &fresh_prompt,
            )?;
        }
        apply_reply(job, &reply, &mut session.id, &mut session.resume);

        let mut exam_written = false;
        if job.kind == "thread.answer" {
            exam_written = self.complete_tutor_answer(
                job,
                &target,
                &mut session,
                &mut reply,
                provider,
                &fresh_prompt,
            )?;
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
                        summary =
                            self.apply_classify(&target.course_dir, &job.course, structured)?;
                        if !changed.iter().any(|p| p == "materials.json") {
                            changed.push("materials.json".to_owned());
                        }
                    } else if answer.trim().is_empty() {
                        return Err("the sorter returned no rules".to_owned());
                    }
                }
                "course.plan" => {
                    let _ = materials::mark_planned(&target.course_dir, None);
                    self.events.publish(json!({
                        "type": "changed",
                        "course": job.course,
                        "what": "materials",
                    }));
                }
                "exam.grade" if !attempt_id.is_empty() => {
                    let graded = self.apply_exam_grade(job, &attempt_id, &reply)?;
                    exam_written = true;
                    if !graded.is_empty() {
                        answer = graded.clone();
                        summary = graded;
                    }
                }
                "bank.build" | "bank.extend" => self.verify_bank(job, &target.study_dir)?,
                _ => {}
            }
        }
        if job.kind == "thread.answer" && summary.chars().count() > 300 {
            let truncated: String = summary.chars().take(300).collect();
            summary = format!("{truncated}…");
        }

        apply_reply(job, &reply, &mut session.id, &mut session.resume);
        self.finish_thread(
            job,
            Ok(answer.as_str()),
            &session.id,
            session.resume,
            provider,
        )?;
        job.result = Some(JobResult {
            summary: clip(&summary, MAX_OUTPUT_CHARS),
            changed,
        });
        Ok(exam_written)
    }

    fn course_target(&self, job: &Job) -> Result<CourseTarget, String> {
        let library = self.state.library();
        let course = library
            .course(&job.course)
            .map_err(|error| format!("course lookup failed: {error}"))?
            .ok_or_else(|| "unknown course".to_owned())?;
        if course.restricted {
            return Err("restricted courses cannot run AI jobs".to_owned());
        }
        let course_dir = library
            .course_dir(&job.course)
            .map_err(|error| format!("course lookup failed: {error}"))?
            .ok_or_else(|| "unknown course".to_owned())?;
        Ok(CourseTarget {
            course,
            study_dir: course_dir.join("study"),
            course_dir,
        })
    }

    /// Load the question thread and the lesson's tutor session, if they exist.
    fn load_thread(
        &self,
        job: &Job,
        target: &CourseTarget,
        provider: &str,
        inputs: &mut JobInputs,
    ) {
        let lesson = param_str(&job.params, "lesson");
        let root = self.state.library_root_display();
        let root = Path::new(&root);
        let thread_id = param_str(&job.params, "thread");
        let threads = crate::tutor::threads_path_in(root, &job.course, lesson)
            .and_then(|path| crate::tutor::load_threads(&path))
            .unwrap_or_else(|error| {
                tracing::warn!(job_id = %job.id, error = ?error, "could not read the lesson's threads");
                Default::default()
            })
            .threads;
        if let Some(thread) = threads.iter().find(|thread| thread.id == thread_id)
            && let Ok(value) = serde_json::to_value(thread)
        {
            inputs.thread.insert("thread".to_owned(), value);
            if let Some(meta) = tutor_input::lesson_meta(&target.study_dir, lesson) {
                inputs.thread.insert("lesson".to_owned(), meta);
            }
            let earlier = tutor_input::earlier(&threads, thread_id);
            if !earlier.is_empty() {
                inputs.thread.insert("earlier".to_owned(), json!(earlier));
            }
            let syllabus = self
                .state
                .library()
                .syllabus(&job.course)
                .unwrap_or_default();
            let course = tutor_input::TutorCourse {
                course_dir: &target.course_dir,
                study_dir: &target.study_dir,
                primary_lang: &target.course.primary_language,
                syllabus: &syllabus,
            };
            inputs.tutor_docs = tutor_input::docs(&course, lesson, thread);
        }
        if let Ok((id, resume)) = crate::tutor::tutor_session(root, &job.course, lesson, provider) {
            inputs.session = Session { id, resume };
        }
    }

    /// The prompt variables, with the context this job kind needs.
    fn course_prompt_vars(
        &self,
        job: &Job,
        target: &CourseTarget,
        inputs: &JobInputs,
    ) -> PromptVars {
        let course_dir = &target.course_dir;
        let mut vars = self.build_prompt_vars(job, &target.course, course_dir, &target.study_dir);
        match job.kind.as_str() {
            "materials.classify" => {
                vars.context = classify_context_value(course_dir, target.course.restricted);
            }
            "course.plan" if job.params.get("update") == Some(&Value::Bool(true)) => {
                let items = materials::load(course_dir)
                    .map(|st| materials::unplanned(&st.items()))
                    .unwrap_or_default();
                vars.context = json!({ "new_files": items });
            }
            "exam.grade" => {
                if let Some(pending) = &inputs.pending {
                    vars.context = serde_json::to_value(pending).unwrap_or(Value::Null);
                    if inputs.single_call {
                        vars.docs
                            .extend(grading::grade_sources(course_dir, pending));
                    }
                }
            }
            "thread.answer" if !inputs.thread.is_empty() => {
                vars.context = serde_json::to_value(&inputs.thread).unwrap_or(Value::Null);
                vars.docs.clone_from(&inputs.tutor_docs);
                vars.extra = tutor_input::ANSWER_NOW.to_owned();
            }
            _ => {}
        }
        vars
    }

    /// The full prompt and output schema for a run that starts from nothing.
    fn fresh_prompt(
        &self,
        job: &Job,
        provider: &str,
        attempt: usize,
        vars: &PromptVars,
        inputs: &JobInputs,
    ) -> Result<(String, String), String> {
        let mut vars = vars.clone();
        let mut schema = agent::prompt::schema_for(&job.kind).unwrap_or_default();
        if job.kind == "exam.grade" && provider == "codex" {
            schema = exam::CODEX_GRADE_SCHEMA.to_owned();
            vars.extra = CODEX_GRADE_NOTE.to_owned();
        }
        let mut prompt = agent::prompt::assemble(&job.kind, &vars)?;
        if is_repair(job) {
            prompt.push_str(REPAIR_NOTE);
        }
        let resume_of = param_str(&job.params, "resume_of");
        if !resume_of.is_empty()
            && let Some(previous) = self.store.get(resume_of)
        {
            prompt.push_str(&handoff_note(&previous));
        }
        if attempt > 0 {
            prompt.push_str(PARTIAL_NOTE);
        }
        if inputs.single_call {
            prompt.push_str(SINGLE_CALL_NOTE);
        }
        Ok((prompt, schema))
    }

    /// The request for one step of the failover chain. Only the first step may
    /// continue the tutor session: later ones use another provider.
    fn step_request(
        &self,
        job: &Job,
        step: &model::RunStep,
        attempt: usize,
        vars: &PromptVars,
        inputs: &JobInputs,
    ) -> Result<ProviderRequest, String> {
        let (mut prompt, schema) = self.fresh_prompt(job, &step.provider, attempt, vars, inputs)?;
        let resume = attempt == 0 && inputs.session.can_resume();
        if job.kind == "thread.answer" && resume {
            let vars = crate::tutor::TutorVars {
                docs: inputs
                    .tutor_docs
                    .iter()
                    .map(|doc| crate::tutor::TutorDoc {
                        title: doc.title.clone(),
                        body: doc.body.clone(),
                    })
                    .collect(),
                context: inputs.thread.clone(),
            };
            prompt = crate::tutor::followup_prompt(&crate::tutor::followup_context(&vars));
            prompt.push_str(&format!("\n{}\n", tutor_input::ANSWER_NOW));
            if is_repair(job) {
                prompt.push_str(REPAIR_NOTE);
            }
        }
        let session = if resume { &inputs.session.id } else { "" };
        let mut request = self.provider_request(job, &step.provider, prompt, session, resume);
        if !step.model.is_empty() {
            request.model = step.model.clone();
        }
        if !step.effort.is_empty() {
            request.effort = Some(step.effort.clone());
        }
        request.schema = schema;
        request.no_tools |= inputs.single_call || step.provider == "http";
        Ok(request)
    }

    fn was_cancelled(&self, job: &Job, error: &str) -> bool {
        error == "cancelled" || self.store.is_cancelled(&job.id)
    }

    /// The provider run failed. A resumed tutor session gets one fresh start;
    /// everything else ends with the error, saved on the thread and published.
    fn retry_tutor_or_fail(
        &self,
        job: &mut Job,
        error: String,
        session: &mut Session,
        provider: &str,
        tier: &str,
        fresh_prompt: &str,
    ) -> Result<(ProviderReply, model::RunStep), String> {
        if self.was_cancelled(job, &error) {
            return Err(self.fail_thread(job, "cancelled".to_owned(), session, provider));
        }
        if job.kind != "thread.answer" || !session.resume {
            return Err(self.fail_thread(job, error, session, provider));
        }
        *session = Session::default();
        self.restart_tutor(job, provider, tier, fresh_prompt, &error)
            .map_err(|error| self.fail_thread(job, error, session, provider))
    }

    /// A resumed session answered with nothing: ask again in a fresh one and
    /// keep the usage of both runs.
    fn replace_empty_answer(
        &self,
        job: &mut Job,
        reply: &mut ProviderReply,
        session: &mut Session,
        provider: &str,
        tier: &str,
        fresh_prompt: &str,
    ) -> Result<(), String> {
        *session = Session::default();
        let mut spent = std::mem::take(reply);
        *reply = match self.restart_tutor(job, provider, tier, fresh_prompt, "empty answer") {
            Ok((fresh, _)) => fresh,
            Err(error) => return Err(self.fail_thread(job, error, session, provider)),
        };
        absorb_usage(reply, &mut spent);
        Ok(())
    }

    fn mark_grading_failed(&self, job: &Job, attempt_id: &str, error: &str) {
        if let Ok(store) = self.exam_store(&job.course) {
            let _ = store.mark_grading_error(attempt_id, &format!("grading job failed: {error}"));
        }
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
    ) -> PromptVars {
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

        PromptVars {
            carrel,
            c4_style: crate::config::runtime_asset("carrel-c4.iuml"),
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

fn is_repair(job: &Job) -> bool {
    job.params.get("repair") == Some(&Value::Bool(true))
}

/// The model set on the job, else the one from the settings.
fn selected_model(job: &Job) -> String {
    if !job.model.is_empty() {
        return job.model.clone();
    }
    Config::load()
        .settings
        .get("model")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned()
}

/// Add the usage of a second provider call to `dst`.
fn absorb_usage(dst: &mut ProviderReply, src: &mut ProviderReply) {
    add_usage(&mut dst.usage, std::mem::take(&mut src.usage));
    add_usage_maps(&mut dst.usage_by_provider, src.usage_by_provider.take());
    add_usage_maps(&mut dst.usage_by_model, src.usage_by_model.take());
}
