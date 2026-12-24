//! Whole-bank validation. Findings are returned without the
//! `exam/bank.json: ` prefix added by the caller.

use super::diagram_ref::validate_diagram_ref;
use super::{Bank, CLOSED, Concept, FORMATS, Matcher, Variant, answer_key};
use crate::library::validate::{CourseInfo, valid_timestamp};
use crate::visual::envelope;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::path::Path;

/// Validate bank.json bytes with the course context. `modules` is empty when
/// the course has no syllabus modules, which skips the topic parity check.
pub(in crate::library) fn validate(
    data: &[u8],
    info: &CourseInfo,
    modules: &[String],
    course_dir: &Path,
) -> (Vec<String>, Vec<String>) {
    let data = crate::fsutil::strip_bom(data);
    let bank: Bank = match serde_json::from_slice(data) {
        Ok(bank) => bank,
        Err(error) => return (vec![format!("bank.json: {error}")], Vec::new()),
    };
    let mut checker = Checker {
        info,
        course_dir,
        topic_ids: bank.topics.iter().map(|t| t.id.as_str()).collect(),
        ids: IdCounts::default(),
        errors: Vec::new(),
        warnings: Vec::new(),
    };
    checker.timestamps("bank.json", &[&bank.created, &bank.updated]);
    checker.topics(&bank, modules);
    for (index, concept) in bank.concepts.iter().enumerate() {
        checker.concept(index, concept);
    }
    for id in checker.ids.duplicates() {
        checker.errors.push(format!("duplicate id {id}"));
    }
    (checker.errors, checker.warnings)
}

struct Checker<'a> {
    info: &'a CourseInfo,
    course_dir: &'a Path,
    topic_ids: HashSet<&'a str>,
    ids: IdCounts,
    errors: Vec<String>,
    warnings: Vec<String>,
}

impl Checker<'_> {
    fn error(&mut self, message: String) {
        self.errors.push(message);
    }

    fn timestamps(&mut self, owner: &str, values: &[&str]) {
        if values.iter().any(|v| !v.is_empty() && !valid_timestamp(v)) {
            self.error(format!("{owner}: timestamps must be RFC 3339"));
        }
    }

    /// Topics need an id and a title, and must match the syllabus modules.
    fn topics(&mut self, bank: &Bank, modules: &[String]) {
        for topic in &bank.topics {
            if topic.id.is_empty() {
                self.error("topic without id".to_owned());
            }
            if topic.title.is_empty() {
                self.error(format!("topic {}: no title", topic.id));
            }
        }
        if modules.is_empty() {
            return;
        }
        let module_ids: HashSet<&str> = modules.iter().map(String::as_str).collect();
        let extra: Vec<&str> = bank
            .topics
            .iter()
            .map(|t| t.id.as_str())
            .filter(|t| !module_ids.contains(t))
            .collect();
        let missing: Vec<&str> = modules
            .iter()
            .map(String::as_str)
            .filter(|m| !self.topic_ids.contains(m))
            .collect();
        if !extra.is_empty() {
            self.error(format!(
                "bank topics not in syllabus modules: {} (topics must equal the module ids)",
                extra.join(", ")
            ));
        }
        if !missing.is_empty() {
            self.error(format!(
                "syllabus modules missing from bank topics: {}",
                missing.join(", ")
            ));
        }
    }

    fn concept(&mut self, index: usize, concept: &Concept) {
        let id = &concept.id;
        if id.is_empty() {
            self.error(format!("concept #{}: no id", index + 1));
            return;
        }
        self.ids.add(id);
        self.timestamps(
            &format!("concept {id}"),
            &[&concept.created, &concept.updated],
        );
        if !self.topic_ids.contains(concept.topic.as_str()) {
            self.error(format!("{id}: unknown topic {}", concept.topic));
        }
        if concept.title.is_empty() {
            self.error(format!("{id}: no title"));
        }
        if concept.sources.is_empty() {
            self.error(format!("{id}: no sources"));
        }
        for lesson in &concept.lessons {
            if !self.info.lesson_ids.contains(lesson) {
                self.warnings
                    .push(format!("{id}: lesson {lesson} is not in the syllabus"));
            }
        }

        let mut translations = Translations::new(self.info);
        translations.check(&concept.title);

        let variants = self.parse_variants(concept);
        let formats: HashSet<&str> = variants.iter().map(|v| v.format.as_str()).collect();
        if concept.variants.len() < 2 {
            self.error(format!("{id}: fewer than 2 variants"));
        }
        if formats.len() < 2 {
            self.error(format!("{id}: all variants share one format"));
        }
        for variant in &variants {
            self.variant(id, variant, &mut translations);
        }
        if let Some(gaps) = translations.summary() {
            self.warnings.push(format!(
                "{id}: text fields missing a course language ({gaps})"
            ));
        }
    }

    /// Parse each variant on its own, so one bad variant does not hide the rest.
    fn parse_variants(&mut self, concept: &Concept) -> Vec<Variant> {
        let mut variants = Vec::new();
        for (index, raw) in concept.variants.iter().enumerate() {
            match serde_json::from_value::<Variant>(raw.clone()) {
                Ok(variant) => {
                    self.timestamps(
                        &format!("variant {}", variant.id),
                        &[&variant.created, &variant.updated],
                    );
                    variants.push(variant);
                }
                Err(error) => {
                    self.error(format!("{}: variant #{}: {error}", concept.id, index + 1));
                }
            }
        }
        variants
    }

    fn variant(&mut self, concept_id: &str, variant: &Variant, translations: &mut Translations) {
        let vid = if variant.id.is_empty() {
            self.error(format!("{concept_id}: variant without id"));
            format!("{concept_id}.?")
        } else {
            self.ids.add(&variant.id);
            variant.id.clone()
        };
        let vid = vid.as_str();
        let format = variant.format.as_str();
        if !FORMATS.contains(&format) {
            self.error(format!("{vid}: bad format {format}"));
            return;
        }
        if variant.prompt.is_empty() {
            self.error(format!("{vid}: no prompt"));
        }
        if variant.model_answer.is_empty() {
            self.error(format!("{vid}: no model_answer"));
        }
        translations.check_variant(variant);
        if !variant.env.trim().is_empty() && !crate::sandbox::is_valid_preset(&variant.env) {
            self.error(format!(
                "{vid}: unknown sandbox env {:?} (expected one of: {})",
                variant.env,
                crate::sandbox::preset_ids().join(", ")
            ));
        }

        let has_matcher = self.matcher(variant, vid);
        if CLOSED.contains(&format) {
            self.closed(variant, vid);
        } else if format == "code_write" {
            self.code_write(variant, vid, has_matcher);
        } else if variant.rubric.is_empty() && !has_matcher {
            self.error(format!("{vid}: open format without rubric"));
        }
        self.diagrams(variant, vid);
        if matches!(format, "pick_false" | "justify_options" | "spot_error")
            && variant.rubric.is_empty()
        {
            self.error(format!("{vid}: {format} needs a justification rubric"));
        }
        if matches!(format, "mcq" | "pick_false") && self.has_giveaway_option(variant) {
            self.error(format!(
                "{vid}: one option is much longer than the others (gives the answer away)"
            ));
        }
        self.rubric(variant, vid);
    }

    /// Check the matcher and return whether the variant has a usable one.
    fn matcher(&mut self, variant: &Variant, vid: &str) -> bool {
        let Some(raw) = variant.matcher.as_ref().filter(|v| !v.is_null()) else {
            return false;
        };
        match serde_json::from_value::<Matcher>(raw.clone()) {
            Ok(matcher) => {
                if !matcher.is_valid() {
                    self.error(format!("{vid}: invalid matcher parameters"));
                }
                if variant.rubric.is_empty() && variant.choice_points == 0.0 {
                    self.error(format!(
                        "{vid}: matcher without rubric requires choice_points"
                    ));
                }
                true
            }
            Err(error) => {
                self.error(format!("{vid}: bad matcher: {error}"));
                false
            }
        }
    }

    fn closed(&mut self, variant: &Variant, vid: &str) {
        let needs_options = !matches!(variant.format.as_str(), "hotspot" | "code_trace");
        if needs_options && variant.options.is_empty() {
            self.error(format!("{vid}: closed format without options"));
        }
        if variant.choice_points == 0.0 {
            self.error(format!("{vid}: closed format without choice_points"));
        }
        answer_key::check(variant, vid, &mut self.errors);
    }

    fn code_write(&mut self, variant: &Variant, vid: &str, has_matcher: bool) {
        if variant.language.trim().is_empty() {
            self.error(format!("{vid}: code_write requires language"));
        }
        let has_sample_tests = value_has_tests(&variant.sample_tests);
        let has_tests = value_has_tests(&variant.tests);
        if variant.rubric.is_empty() && !has_matcher && !has_tests {
            self.error(format!(
                "{vid}: code_write requires at least one of rubric, matcher, or tests"
            ));
        }
        if !variant.env.trim().is_empty()
            && (has_sample_tests || has_tests)
            && variant.oracle.trim().is_empty()
        {
            self.warnings.push(format!(
                "{vid}: code_write with env and tests should provide oracle for solvability verification"
            ));
        }
    }

    fn diagrams(&mut self, variant: &Variant, vid: &str) {
        let is_label = variant.format == "label_diagram";
        for (diagram, field, check_mask) in [
            (&variant.diagram, "diagram", is_label),
            (&variant.solution_diagram, "solution_diagram", false),
        ] {
            if let Some(diagram) = diagram {
                validate_diagram_ref(
                    diagram,
                    field,
                    vid,
                    check_mask,
                    self.course_dir,
                    &mut self.errors,
                    &mut self.warnings,
                );
            }
        }
    }

    /// One option far longer than average tends to reveal the right answer.
    fn has_giveaway_option(&self, variant: &Variant) -> bool {
        if variant.options.is_empty() {
            return false;
        }
        let primary = &self.info.primary_language;
        let languages: &[String] = if self.info.languages.is_empty() {
            std::slice::from_ref(primary)
        } else {
            &self.info.languages
        };
        languages.iter().any(|lang| {
            let lengths = variant
                .options
                .iter()
                .map(|option| option.resolve(lang, primary).chars().count());
            let longest = lengths.clone().max().unwrap_or(0) as f64;
            let average = lengths.sum::<usize>() as f64 / variant.options.len() as f64;
            longest > 1.6 * average + 10.0
        })
    }

    fn rubric(&mut self, variant: &Variant, vid: &str) {
        let mut ids = HashSet::new();
        let mut duplicate = false;
        for point in &variant.rubric {
            duplicate |= !ids.insert(point.id.as_str());
            if point.pts <= 0.0 {
                self.error(format!("{vid}: rubric point {} has no pts", point.id));
            }
        }
        if duplicate {
            self.error(format!("{vid}: duplicate rubric ids"));
        }
    }
}

/// Counts concept and variant ids, remembering the order they first appear in.
#[derive(Default)]
struct IdCounts {
    counts: HashMap<String, usize>,
    order: Vec<String>,
}

impl IdCounts {
    fn add(&mut self, id: &str) {
        let count = self.counts.entry(id.to_owned()).or_insert(0);
        if *count == 0 {
            self.order.push(id.to_owned());
        }
        *count += 1;
    }

    fn duplicates(&self) -> impl Iterator<Item = &String> {
        self.order.iter().filter(|id| self.counts[*id] > 1)
    }
}

/// Counts the texts of one concept that lack a translation, per course language.
struct Translations<'a> {
    info: &'a CourseInfo,
    missing: HashMap<&'a str, usize>,
}

impl<'a> Translations<'a> {
    fn new(info: &'a CourseInfo) -> Self {
        Self {
            info,
            missing: HashMap::new(),
        }
    }

    fn check(&mut self, text: &envelope::Text) {
        if self.info.languages.len() < 2 || matches!(text, envelope::Text::Empty) {
            return;
        }
        for lang in &self.info.languages {
            if !has_lang_text(text, lang, &self.info.primary_language) {
                *self.missing.entry(lang.as_str()).or_insert(0) += 1;
            }
        }
    }

    fn check_variant(&mut self, variant: &Variant) {
        self.check(&variant.prompt);
        self.check(&variant.model_answer);
        for option in &variant.options {
            self.check(option);
        }
        for point in &variant.rubric {
            self.check(&point.point);
        }
        for diagram in [&variant.diagram, &variant.solution_diagram]
            .into_iter()
            .flatten()
        {
            self.check(&diagram.caption);
        }
    }

    /// `"2 without fr, 1 without en"` in course-language order, if any are missing.
    fn summary(&self) -> Option<String> {
        let parts: Vec<String> = self
            .info
            .languages
            .iter()
            .filter_map(|lang| {
                let count = self.missing.get(lang.as_str())?;
                Some(format!("{count} without {lang}"))
            })
            .collect();
        (!parts.is_empty()).then(|| parts.join(", "))
    }
}

fn has_lang_text(text: &envelope::Text, lang: &str, primary: &str) -> bool {
    let Ok(value) = serde_json::to_value(text) else {
        return false;
    };
    crate::library::validate::has_lang(Some(&value), lang, primary)
}

pub(super) fn value_has_tests(val: &Value) -> bool {
    match val {
        Value::Null => false,
        Value::Array(list) => !list.is_empty(),
        Value::String(s) => !s.trim().is_empty(),
        Value::Object(map) => !map.is_empty(),
        _ => true,
    }
}
