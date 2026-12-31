//! What D2 and PlantUML sources share: `carrel:` directives, icons named in the
//! source, and warnings carried inside the SVG until they are printed.

use super::envelope::Credit;
use super::theme::esc;
use crate::fsutil;
use std::collections::BTreeMap;
use std::path::Path;

/// Fetches one icon into a file. Injected so tests stay offline.
pub type FetchIcon<'a> = &'a (dyn Fn(&str, &Path) -> Result<Option<Credit>, String> + Sync);

/// Packs a diagram may name directly, as in `icon: tech:kubernetes`.
const PACKS: &[&str] = &[
    "logo", "tech", "devicon", "simple", "infra", "ui", "bio", "med", "servier", "wiki", "illus",
    "elec", "geo",
];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Directives {
    pub layout: String,
    pub sketch: Option<bool>,
    pub animate_ms: Option<u32>,
    /// `(class or colour name, meaning)`
    pub legend: Vec<(String, String)>,
    pub no_legend: bool,
    /// `(alias, spec)`
    pub assets: Vec<(String, String)>,
}

fn pairs(list: &str) -> Vec<(String, String)> {
    list.split(',')
        .filter_map(|part| part.split_once(':'))
        .map(|(a, b)| (a.trim().to_owned(), b.trim().to_owned()))
        .filter(|(a, b)| !a.is_empty() && !b.is_empty())
        .collect()
}

/// Reads `# carrel: ...` (D2) and `' carrel: ...` (PlantUML) comment lines.
/// `legend=` and `assets=` take the rest of their line.
pub fn directives(source: &str) -> Directives {
    let mut d = Directives::default();
    for line in source.lines() {
        let Some(body) = line
            .trim_start()
            .strip_prefix(['#', '\''])
            .and_then(|rest| rest.trim_start().strip_prefix("carrel:"))
        else {
            continue;
        };
        let mut words = body.trim();
        for key in ["legend=", "assets="] {
            let Some(at) = words.find(key) else { continue };
            let list = words[at + key.len()..].trim();
            if key == "assets=" {
                d.assets.extend(pairs(list));
            } else if matches!(list, "none" | "off" | "false") {
                d.no_legend = true;
            } else {
                d.legend.extend(pairs(list));
            }
            words = &words[..at];
        }
        for (key, value) in words.split_whitespace().filter_map(|w| w.split_once('=')) {
            match key {
                "layout" => d.layout = value.to_ascii_lowercase(),
                "sketch" => d.sketch = Some(matches!(value, "true" | "yes" | "1")),
                "animate" => d.animate_ms = value.parse().ok().filter(|ms| *ms > 0),
                _ => {}
            }
        }
    }
    d
}

pub fn is_icon_spec(value: &str) -> bool {
    value.split_once(':').is_some_and(|(pack, name)| {
        PACKS.contains(&pack) && !name.is_empty() && !name.starts_with("//")
    })
}

/// File name an icon named directly in the source is stored under.
pub fn alias_for(spec: &str) -> String {
    let mut out = String::new();
    for c in spec.to_ascii_lowercase().chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c);
        } else if !out.ends_with('-') {
            out.push('-');
        }
    }
    let out = out.trim_matches('-');
    out[..out.len().min(80)].to_owned()
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Default)]
struct Kept {
    spec: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    credit: Option<Credit>,
}

/// Public-domain and MIT-style pictures ask for no line in the caption.
fn needs_credit(credit: &Credit) -> bool {
    let licence = credit.license.as_deref().unwrap_or("").to_uppercase();
    ![
        "PUBLIC", "PD", "CC0", "CC-0", "MIT", "ISC", "APACHE", "BSD", "BRAND",
    ]
    .iter()
    .any(|free| licence.contains(free))
}

const KEPT: &str = "sources.json";

fn read_kept(assets: &Path) -> BTreeMap<String, Kept> {
    std::fs::read(assets.join(KEPT))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

/// Credit for one downloaded picture. A credit just received is stored; later
/// drawings of the same file, which download nothing, read it back.
pub fn picture_credit(
    assets: &Path,
    name: &str,
    spec: &str,
    fresh: Option<super::Credit>,
) -> Option<super::Credit> {
    let file = assets.join(KEPT);
    fsutil::with_path_lock(&file, || {
        let mut kept = read_kept(assets);
        if fresh.is_none() {
            return kept.remove(name).and_then(|k| k.credit);
        }
        let entry = Kept {
            spec: spec.to_owned(),
            credit: fresh.clone(),
        };
        kept.insert(name.to_owned(), entry);
        if let Ok(bytes) = serde_json::to_vec_pretty(&kept)
            && let Err(error) = fsutil::write_atomic(&file, &bytes)
        {
            tracing::warn!(%error, "could not store a picture credit");
        }
        fresh
    })
}

/// Finds a stored icon, whichever image format it came in.
pub fn icon_file(dir: &Path, alias: &str) -> Option<String> {
    ["svg", "png", "jpg"]
        .iter()
        .map(|ext| format!("{alias}.{ext}"))
        .find(|name| dir.join("assets").join(name).is_file())
}

/// Fetches every missing icon at once into `<dir>/assets`. An icon that cannot
/// be fetched becomes a warning, so the diagram is still drawn. `sources.json`
/// remembers where each icon came from: a changed spec is fetched again, and
/// credits survive.
pub fn fetch_icons(dir: &Path, wanted: &[(String, String)], fetch: FetchIcon<'_>) -> Vec<String> {
    if wanted.is_empty() {
        return Vec::new();
    }
    let assets = dir.join("assets");
    let mut warnings = Vec::new();
    if let Err(error) = std::fs::create_dir_all(&assets) {
        return vec![format!("cannot create {}: {error}", assets.display())];
    }
    let mut kept = read_kept(&assets);
    let mut missing: Vec<&(String, String)> = wanted
        .iter()
        .filter(|(alias, spec)| {
            icon_file(dir, alias).is_none() || kept.get(alias).is_some_and(|k| &k.spec != spec)
        })
        .collect();
    missing.sort();
    missing.dedup();
    let results: Vec<_> = std::thread::scope(|scope| {
        let mut done = Vec::new();
        for group in missing.chunks(8) {
            let running: Vec<_> = group
                .iter()
                .map(|(alias, spec)| {
                    let assets = &assets;
                    scope.spawn(move || {
                        if !fsutil::valid_name(alias) {
                            return Err("bad alias".to_owned());
                        }
                        let svg = assets.join(format!("{alias}.svg"));
                        fetch(spec, &svg).or_else(|error| {
                            // Photographs and bitmap logos say which file type they need.
                            let ext = [".png", ".jpg"].into_iter().find(|e| error.contains(e));
                            match ext {
                                Some(ext) => fetch(spec, &assets.join(format!("{alias}{ext}"))),
                                None => Err(error),
                            }
                        })
                    })
                })
                .collect();
            for handle in running {
                done.push(
                    handle
                        .join()
                        .unwrap_or_else(|_| Err("fetch failed".to_owned())),
                );
            }
        }
        done
    });
    let changed = !missing.is_empty();
    for ((alias, spec), result) in missing.into_iter().zip(results) {
        match result {
            Ok(credit) => {
                kept.insert(
                    alias.clone(),
                    Kept {
                        spec: spec.clone(),
                        credit,
                    },
                );
            }
            Err(error) => warnings.push(format!(
                "icon {spec} was left out ({error}); find one with `carrel asset search \"{}\"`",
                spec.split_once(':').map_or(spec.as_str(), |(_, name)| name)
            )),
        }
    }
    if changed && let Ok(bytes) = serde_json::to_vec_pretty(&kept) {
        let _ = fsutil::write_atomic(&assets.join(KEPT), &bytes);
    }
    for (alias, _) in wanted {
        if let Some(credit) = kept.get(alias).and_then(|k| k.credit.as_ref())
            && needs_credit(credit)
        {
            warnings.push(format!(
                "credit the icon {alias} in the caption: {} ({})",
                credit.author.as_deref().unwrap_or("author unknown"),
                credit.license.as_deref().unwrap_or("licence unknown")
            ));
        }
    }
    warnings
}

/// Hides warnings in the SVG; `quality::analyze_svg` reads them back.
pub fn with_warnings(mut svg: String, warnings: &[String]) -> String {
    if let Some(at) = svg.rfind("</svg>") {
        let marks: String = warnings
            .iter()
            .map(|w| format!("<g data-scene-warning=\"{}\"/>", esc(w)))
            .collect();
        svg.insert_str(at, &marks);
    }
    svg
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_keeps_its_credit_when_drawn_again() {
        let dir = tempfile::tempdir().unwrap();
        let credit = Credit {
            asset: "wiki:Plate.svg".to_owned(),
            author: Some("A".to_owned()),
            ..Credit::default()
        };
        picture_credit(dir.path(), "atlas-plate", "wiki:Plate.svg", Some(credit));
        let again = picture_credit(dir.path(), "atlas-plate", "wiki:Plate.svg", None).unwrap();
        assert_eq!(again.author.as_deref(), Some("A"));
        assert!(picture_credit(dir.path(), "other", "wiki:B.svg", None).is_none());
    }

    #[test]
    fn directives_work_in_both_comment_styles() {
        let d = directives(
            "# carrel: layout=elk sketch=false animate=900\n' carrel: assets=k8s:tech:kubernetes, u:ui:user#2563eb\n# carrel: legend=focus:Leader,ok:Vote granted\n",
        );
        assert_eq!(d.layout, "elk");
        assert_eq!(d.sketch, Some(false));
        assert_eq!(d.animate_ms, Some(900));
        assert_eq!(d.assets[0], ("k8s".into(), "tech:kubernetes".into()));
        assert_eq!(d.assets[1].1, "ui:user#2563eb");
        assert_eq!(d.legend[1], ("ok".into(), "Vote granted".into()));
        assert!(directives("# carrel: legend=none").no_legend);
    }

    #[test]
    fn icons_are_fetched_once_and_failures_are_only_warnings() {
        let dir = tempfile::tempdir().unwrap();
        let calls = std::sync::Mutex::new(0);
        let fetch = |spec: &str, out: &Path| {
            *calls.lock().unwrap() += 1;
            if spec == "tech:none" {
                return Err("not found".to_owned());
            }
            if spec.starts_with("wiki:") && out.extension().unwrap() == "svg" {
                return Err("this is a PNG: write it to a .png file".to_owned());
            }
            std::fs::write(out, "<svg/>").map_err(|e| e.to_string())?;
            Ok(None)
        };
        let want = |spec: &str| vec![(alias_for(spec), spec.to_owned())];
        assert!(fetch_icons(dir.path(), &want("tech:rust"), &fetch).is_empty());
        assert!(fetch_icons(dir.path(), &want("tech:rust"), &fetch).is_empty());
        assert_eq!(*calls.lock().unwrap(), 1);
        assert!(fetch_icons(dir.path(), &want("tech:none"), &fetch)[0].contains("tech:none"));
        assert!(fetch_icons(dir.path(), &want("wiki:Logo.png"), &fetch).is_empty());
        assert_eq!(
            icon_file(dir.path(), "wiki-logo-png").as_deref(),
            Some("wiki-logo-png.png")
        );
        // The same alias with another icon is fetched again.
        let again = vec![("tech-rust".to_owned(), "tech:go".to_owned())];
        let before = *calls.lock().unwrap();
        fetch_icons(dir.path(), &again, &fetch);
        assert_eq!(*calls.lock().unwrap(), before + 1);
    }
}
