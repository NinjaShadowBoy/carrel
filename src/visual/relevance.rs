//! Does a lesson diagram talk about its lesson? Compares the words drawn with
//! the words written, so a decorative or off-topic figure is caught at once.

use super::util::html_unescape;
use std::collections::{BTreeSet, HashSet};
use std::path::Path;

/// First letters of a word without accents or case: "réplicas" and "replica" agree.
fn stem(word: &str) -> Option<String> {
    let mut out = String::new();
    for c in word.chars().flat_map(char::to_lowercase) {
        out.push(match c {
            'à' | 'â' | 'ä' | 'á' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'î' | 'ï' | 'í' => 'i',
            'ô' | 'ö' | 'ó' => 'o',
            'ù' | 'û' | 'ü' | 'ú' => 'u',
            'ç' => 'c',
            c if c.is_alphabetic() => c,
            _ => return None,
        });
    }
    (out.chars().count() >= 4).then(|| out.chars().take(5).collect())
}

fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
}

/// Text drawn in an SVG, without styles, titles, picture credits or the
/// generated legend.
pub fn drawn_text(svg: &str) -> Vec<String> {
    let body = svg
        .split("<g class=\"carrel-legend\">")
        .next()
        .unwrap_or("");
    let mut out = Vec::new();
    let mut rest = body;
    while let Some(at) = rest.find("<text") {
        rest = &rest[at..];
        let (Some(open), Some(end)) = (rest.find('>'), rest.find("</text>")) else {
            break;
        };
        if open < end && !rest[..open].contains("class=\"credit\"") {
            let mut plain = String::new();
            let mut tag = false;
            for c in rest[open + 1..end].chars() {
                match c {
                    '<' => {
                        tag = true;
                        plain.push(' ');
                    }
                    '>' => tag = false,
                    c if !tag => plain.push(c),
                    _ => {}
                }
            }
            out.push(html_unescape(plain.trim()));
        }
        rest = &rest[end + 7..];
    }
    out
}

/// Warns when most words of the figure never occur in the lesson it belongs to.
pub fn check(file: &Path, svg: &str) -> Option<String> {
    let lesson = file
        .parent()
        .filter(|d| d.ends_with("diagrams"))?
        .parent()?;
    let mut written = String::new();
    for entry in std::fs::read_dir(lesson).ok()?.flatten() {
        if entry.path().extension().is_some_and(|e| e == "md") {
            written.push_str(&std::fs::read_to_string(entry.path()).unwrap_or_default());
            written.push('\n');
        }
    }
    if written.trim().is_empty() {
        return None;
    }
    if let Some(study) = lesson.parent().and_then(Path::parent) {
        written.push_str(&std::fs::read_to_string(study.join("glossary.json")).unwrap_or_default());
    }
    let known: HashSet<String> = words(&written).filter_map(stem).collect();
    let drawn = drawn_text(svg);
    let mut seen = BTreeSet::new();
    let mut absent = Vec::new();
    for word in drawn.iter().flat_map(|t| words(t)) {
        let Some(stem) = stem(word) else { continue };
        let missing = !known.contains(&stem);
        if seen.insert(stem) && missing {
            absent.push(word);
        }
    }
    if seen.len() < 4 || absent.len() * 2 <= seen.len() {
        return None;
    }
    absent.truncate(8);
    Some(format!(
        "most words here are not in the lesson ({}) — draw the mechanism the lesson explains, with the lesson's own terms",
        absent.join(", ")
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn off_topic_figures_are_reported() {
        let dir = tempfile::tempdir().unwrap();
        let figures = dir.path().join("diagrams");
        std::fs::create_dir(&figures).unwrap();
        let file = figures.join("a.puml");
        let on = "<svg><text>Coordinator</text><text>Réplicas vote</text><text>Prepare</text><text>commit log</text></svg>";
        let off = "<svg><text>Mixer channel</text><text>Fader volume</text><text>Coordinator</text></svg>";
        assert!(check(&file, off).is_none(), "no lesson text yet");
        std::fs::write(
            dir.path().join("lesson.en.md"),
            "The coordinator asks each replica to prepare, then they vote and commit.",
        )
        .unwrap();
        assert!(check(&file, on).is_none());
        let said = check(&file, off).unwrap();
        assert!(
            said.contains("Mixer") && !said.contains("Coordinator"),
            "{said}"
        );
        assert!(
            check(&dir.path().join("a.puml"), off).is_none(),
            "not a lesson figure"
        );
    }
}
