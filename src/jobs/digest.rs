//! PDF digesting (`materials.digest`) and file classification (`materials.classify`).

use super::failover::{apply_reply, clip};
use super::handlers::{FIGURE_BATCH, FIGURE_DPI, MAX_OUTPUT_CHARS, MAX_PEEK_FILES, PEEK_BYTES};
use super::queue::JobRuntime;
use super::store::{Job, JobResult, param_str};
use crate::agent;
use crate::{digest, fsutil, materials, model, pdf};
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, HashSet};
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;

impl JobRuntime {
    pub(super) fn run_materials_digest(&self, job: &mut Job) -> Result<bool, String> {
        let course = self
            .state
            .library()
            .course(&job.course)
            .map_err(|error| format!("course lookup failed: {error}"))?
            .ok_or_else(|| "unknown course".to_owned())?;
        if course.restricted {
            return Err("restricted courses are not digested".to_owned());
        }
        let course_dir = self
            .state
            .library()
            .course_dir(&job.course)
            .map_err(|error| format!("course lookup failed: {error}"))?
            .ok_or_else(|| "unknown course".to_owned())?;
        let study_dir = course_dir.join("study");
        let rel = param_str(&job.params, "file").to_owned();
        if rel.is_empty() {
            return Err("file is required".to_owned());
        }
        let pdf_path = fsutil::safe_join(&course_dir, &rel).map_err(|error| error.to_string())?;
        if !pdf_path.is_file() {
            return Err(format!("PDF not found: {rel}"));
        }

        let engine: Arc<dyn pdf::PdfEngine> = match &self.pdf_factory {
            Some(factory) => factory(&course_dir),
            None => pdf::production_engine(&course_dir),
        };

        let index = digest::load(&study_dir);
        let mut pending: Vec<i32> = Vec::new();
        let mut no_text_set: HashSet<i32> = HashSet::new();
        let mut prior_model = "local".to_owned();

        let text_layer_fresh = index.files.get(&rel).is_some_and(|entry| {
            let md_ok = fsutil::safe_join(&study_dir, &digest::markdown_path(&rel))
                .is_ok_and(|p| p.is_file());
            let size_ok = pdf_path
                .metadata()
                .is_ok_and(|m| m.len() as i64 == entry.size);
            size_ok
                && md_ok
                && fsutil::sha256_file(&pdf_path).is_ok_and(|(hash, _)| hash == entry.sha256)
        });

        if let Some(entry) = index.files.get(&rel)
            && text_layer_fresh
        {
            pending = entry.figures_pending.clone();
            if let Some(m) = &entry.model {
                prior_model = m.clone();
            }
            for &n in &pending {
                let page_text = digest::pages(&study_dir, &rel, n, n);
                if page_text.trim() == format!("## p. {n}\n\n{}", digest::NO_TEXT_MARK) {
                    no_text_set.insert(n);
                }
            }
        } else {
            self.push_log(job, "info", &format!("Reading the text of {rel}"));
            let mut pages = engine
                .pages(&rel)
                .map_err(|error| format!("reading {rel}: {error}"))?;
            pdf::strip_repeated(&mut pages);
            digest::write_local(&course_dir, &rel, &pages).map_err(|e| e.to_string())?;
            for verdict in pdf::analyze(&pages) {
                if verdict.needs_vision() {
                    pending.push(verdict.n);
                    if verdict.no_text {
                        no_text_set.insert(verdict.n);
                    }
                }
            }
            digest::record_pending(&course_dir, &rel, &prior_model, &pending)
                .map_err(|e| e.to_string())?;
            self.push_log(
                job,
                "info",
                &format!(
                    "{} pages transcribed from the text layer; {} with figures or no text",
                    pages.len(),
                    pending.len()
                ),
            );
        }

        if pending.is_empty() || self.provider.is_offline() {
            self.events.publish(json!({
                "type": "changed",
                "course": job.course,
                "what": "materials",
            }));
            job.result = Some(JobResult {
                summary: format!("{rel}: transcribed without AI"),
                changed: vec![digest::markdown_path(&rel), "digest/index.json".to_owned()],
            });
            return Ok(false);
        }

        let split_at = pending.len().min(FIGURE_BATCH);
        let batch = pending[..split_at].to_vec();
        let rest_tail = pending[split_at..].to_vec();
        let pngs = engine
            .render_png(&rel, &batch, FIGURE_DPI)
            .map_err(|e| e.to_string())?;

        let figs_dir = study_dir.join("digest").join(".figures").join(&job.id);
        std::fs::create_dir_all(&figs_dir).map_err(|e| e.to_string())?;
        let _figs_guard = FiguresGuard(figs_dir.clone());

        let mut images = Vec::new();
        for &n in &batch {
            let Some(bytes) = pngs.get(&n) else {
                continue;
            };
            let img_path = figs_dir.join(format!("p-{n}.png"));
            fsutil::write_atomic(&img_path, bytes).map_err(|e| e.to_string())?;
            let needs = if no_text_set.contains(&n) {
                "text and figures"
            } else {
                "figures"
            };
            images.push(json!({
                "page": n,
                "image": img_path.to_string_lossy().replace('\\', "/"),
                "needs": needs,
            }));
        }

        self.push_log(
            job,
            "info",
            &format!("Describing the figures of {} pages", images.len()),
        );

        let mut vars = self.build_prompt_vars(job, &course, &course_dir, &study_dir);
        vars.context = json!({ "pdf": rel, "pages": images });
        let prompt = agent::prompt::assemble("materials.digest", &vars)?;
        let schema = agent::prompt::schema_for("materials.digest").unwrap_or_default();
        let provider = self.selected_provider(job);
        let tier = job
            .tier
            .clone()
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| model::TIER_FAST.to_owned());
        let initial_step = model::RunStep {
            provider,
            model: job.model.clone(),
            effort: job.effort.clone().unwrap_or_default(),
        };

        let (mut reply, used_step) =
            self.run_with_failover(job, initial_step, &tier, |job_ref, step, _attempt| {
                let mut req =
                    self.provider_request(job_ref, &step.provider, prompt.clone(), "", false);
                if !step.model.is_empty() {
                    req.model = step.model.clone();
                }
                if !step.effort.is_empty() {
                    req.effort = Some(step.effort.clone());
                }
                req.schema = schema.clone();
                Ok(req)
            })?;

        let mut session = String::new();
        let mut resume = false;
        apply_reply(job, &reply, &mut session, &mut resume);

        #[derive(serde::Deserialize, Default)]
        #[serde(default)]
        struct DigestPageOut {
            page: i32,
            figures: Vec<String>,
            text: String,
        }
        #[derive(serde::Deserialize, Default)]
        #[serde(default)]
        struct DigestVisionOut {
            pages: Vec<DigestPageOut>,
        }

        let raw = reply.structured.clone().ok_or_else(|| {
            "the figure descriptions are not valid JSON: missing output".to_owned()
        })?;
        let out: DigestVisionOut = serde_json::from_value(raw)
            .map_err(|e| format!("the figure descriptions are not valid JSON: {e}"))?;
        let want: HashSet<i32> = batch.iter().copied().collect();
        let mut adds = BTreeMap::new();
        let mut figs = 0usize;
        for pg in out.pages {
            if !want.contains(&pg.page) {
                continue;
            }
            let addition = digest::Addition {
                figures: pg.figures,
                text: if no_text_set.contains(&pg.page) {
                    pg.text
                } else {
                    String::new()
                },
            };
            figs += addition.figures.len();
            adds.insert(pg.page, addition);
        }

        digest::add_to_pages(&course_dir, &rel, &adds).map_err(|e| e.to_string())?;
        let mut rest = rest_tail.clone();
        for n in &batch {
            if !adds.contains_key(n) {
                rest.push(*n);
            }
        }
        rest.sort_unstable();
        rest.dedup();

        let used_model = if !reply.model.is_empty() {
            reply.model.clone()
        } else if !used_step.model.is_empty() {
            used_step.model.clone()
        } else {
            used_step.provider.clone()
        };
        let model_label = if !used_model.is_empty() && !prior_model.contains(&used_model) {
            format!("{prior_model} + {used_model}")
        } else {
            prior_model
        };
        digest::record_pending(&course_dir, &rel, &model_label, &rest)
            .map_err(|e| e.to_string())?;
        self.events.publish(json!({
            "type": "changed",
            "course": job.course,
            "what": "materials",
        }));

        let mut summary = format!(
            "{rel}: text transcribed locally, {figs} figures described on {} pages",
            adds.len()
        );
        if !rest_tail.is_empty() && !adds.is_empty() {
            let mut next_params = Map::new();
            next_params.insert("file".to_owned(), Value::String(rel.clone()));
            let next_job = self.enqueue_followup(Job::new(
                "materials.digest",
                &job.course,
                format!("Preparing course file: {rel}"),
                next_params,
            ));
            summary.push_str(&format!(
                "; {} pages left (task {})",
                rest.len(),
                next_job.id
            ));
        }

        let mut changed = std::mem::take(&mut reply.changed);
        for req_path in [digest::markdown_path(&rel), "digest/index.json".to_owned()] {
            if !changed.contains(&req_path) {
                changed.push(req_path);
            }
        }
        job.result = Some(JobResult {
            summary: clip(&summary, MAX_OUTPUT_CHARS),
            changed,
        });
        Ok(false)
    }

    pub(super) fn apply_classify(
        &self,
        course_dir: &Path,
        course_id: &str,
        structured: &Value,
    ) -> Result<String, String> {
        #[derive(serde::Deserialize, Default)]
        #[serde(default)]
        struct ClassifyRuleOut {
            path: String,
            role: String,
            why: String,
        }
        #[derive(serde::Deserialize, Default)]
        #[serde(default)]
        struct ClassifyOut {
            rules: Vec<ClassifyRuleOut>,
            summary: String,
        }
        let out: ClassifyOut = serde_json::from_value(structured.clone())
            .map_err(|_| "the sorter returned no rules".to_owned())?;
        let rules: Vec<materials::Rule> = out
            .rules
            .into_iter()
            .map(|r| materials::Rule {
                path: r.path,
                role: r.role,
                by: "ai".to_owned(),
                why: (!r.why.trim().is_empty()).then(|| r.why.trim().to_owned()),
                at: None,
            })
            .collect();
        let skipped = materials::apply_ai(course_dir, &rules).map_err(|e| e.to_string())?;
        self.events.publish(json!({
            "type": "changed",
            "course": course_id,
            "what": "materials",
        }));
        let mut summary = out.summary;
        if !skipped.is_empty() {
            summary.push_str(&format!(
                " ({} rules named unknown paths and were skipped)",
                skipped.len()
            ));
        }
        Ok(summary)
    }
}

struct FiguresGuard(PathBuf);

impl Drop for FiguresGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub(super) fn classify_context_value(course_dir: &Path, restricted: bool) -> Value {
    let items = materials::load(course_dir)
        .map(|st| st.items())
        .unwrap_or_default();
    let mut pending_items = Vec::new();
    let mut decided_items = Vec::new();
    for it in items {
        if it.by == "auto" {
            pending_items.push(it);
        } else {
            decided_items.push(it);
        }
    }
    let format_lines = |its: &[materials::MaterialItem], limit: usize| -> Vec<String> {
        let mut out = Vec::new();
        for role in materials::ROLES {
            let subset: Vec<_> = its.iter().filter(|it| it.role == *role).cloned().collect();
            for line in materials::compact(&subset, 8) {
                out.push(format!("{line}  -> {role}"));
            }
        }
        if out.len() > limit {
            let rem = out.len() - limit;
            out.truncate(limit);
            out.push(format!("... and {rem} more"));
        }
        out
    };

    let mut peek = Map::new();
    if !restricted {
        let mut sorted = pending_items.clone();
        sorted.sort_by_key(|it| {
            let lower = it.path.to_ascii_lowercase();
            !(lower.ends_with(".pdf") || lower.ends_with(".md"))
        });
        for it in sorted {
            if peek.len() >= MAX_PEEK_FILES {
                break;
            }
            let lower = it.path.to_ascii_lowercase();
            let is_text = [
                ".md", ".txt", ".tex", ".py", ".java", ".c", ".h", ".go", ".js", ".ts", ".ex",
                ".exs", ".sql", ".rs",
            ]
            .iter()
            .any(|ext| lower.ends_with(ext));
            if !is_text {
                continue;
            }
            if let Ok(full) = fsutil::safe_join(course_dir, &it.path)
                && let Ok(mut f) = std::fs::File::open(full)
            {
                let mut buf = vec![0u8; PEEK_BYTES];
                if let Ok(n) = f.read(&mut buf) {
                    let s = String::from_utf8_lossy(&buf[..n]).trim().to_owned();
                    if !s.is_empty() {
                        peek.insert(
                            it.path.clone(),
                            Value::String(fsutil::clip_text(&s, PEEK_BYTES)),
                        );
                    }
                }
            }
        }
    }
    let mut ctx = json!({
        "course_folder": course_dir.to_string_lossy(),
        "pending": format_lines(&pending_items, 400),
        "decided": format_lines(&decided_items, 80),
    });
    if !peek.is_empty() {
        ctx["peek"] = Value::Object(peek);
    }
    ctx
}
