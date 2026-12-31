//! `asset` and `icon`: search for and fetch openly licensed drawings and logos
//! into a course's study folder.

use carrel_rs::{config, fsutil};
use clap::Subcommand;
use std::path::{Path, PathBuf};

#[derive(Subcommand)]
pub enum AssetAction {
    Search {
        #[arg(long, default_value = "")]
        pack: String,
        query: Vec<String>,
    },
    /// Several searches at once: one quoted word or phrase each, best 3 matches
    Find {
        #[arg(required = true)]
        queries: Vec<String>,
    },
    Fetch {
        #[arg(long, default_value_t = carrel_rs::assets::DEFAULT_SIZE)]
        size: i32,
        spec: String,
        out: PathBuf,
    },
    Resolve {
        #[arg(long)]
        dir: PathBuf,
        #[arg(long, default_value_t = carrel_rs::assets::DEFAULT_SIZE)]
        size: i32,
        items: Vec<String>,
    },
}

pub(super) fn icons_cache_dir() -> PathBuf {
    config::config_dir().join("tools").join("icons")
}

pub(super) fn is_in_study_dir(path: &Path) -> bool {
    let abs = match std::path::absolute(path) {
        Ok(p) => p,
        Err(_) => return false,
    };
    let mut stack = Vec::<String>::new();
    for comp in abs.components() {
        match comp {
            std::path::Component::ParentDir => {
                if stack.pop().is_none() {
                    return false;
                }
            }
            std::path::Component::Normal(seg) => {
                stack.push(seg.to_string_lossy().into_owned());
            }
            _ => {}
        }
    }
    stack.iter().any(|seg| seg == "study")
}

pub(super) fn asset_command(action: AssetAction) -> Result<(), Box<dyn std::error::Error>> {
    let cache = icons_cache_dir();
    match action {
        AssetAction::Search { pack, query } => {
            let joined = query.join(" ");
            let matches = carrel_rs::assets::search(&cache, &pack, &joined)?;
            if matches.is_empty() {
                println!("no assets found");
                return Ok(());
            }
            for m in matches {
                if m.license.is_empty() {
                    println!("{} — {}", m.spec, m.title);
                } else {
                    println!("{} — {} ({})", m.spec, m.title, m.license);
                }
            }
            Ok(())
        }
        AssetAction::Find { queries } => {
            let found = carrel_rs::assets::find_many(&cache, &queries);
            for (query, matches) in queries.iter().zip(found) {
                let line = match matches {
                    Ok(matches) if matches.is_empty() => {
                        "nothing found; try a simpler English word".to_owned()
                    }
                    Ok(matches) => matches
                        .iter()
                        .take(3)
                        .map(|m| m.spec.as_str())
                        .collect::<Vec<_>>()
                        .join("  "),
                    Err(error) => format!("search failed: {error}"),
                };
                println!("{query}: {line}");
            }
            Ok(())
        }
        AssetAction::Fetch { size, spec, out } => {
            if !is_in_study_dir(&out) {
                return Err(
                    "write assets inside a course's study folder, e.g. study/lessons/<lesson>/diagrams/assets/<name>.svg"
                        .into(),
                );
            }
            let res = carrel_rs::assets::fetch(&cache, &spec, &out, size)?;
            println!("{}", res.description);
            if let Some(credit) = res.credit {
                println!("{}", serde_json::to_string(&credit)?);
            }
            Ok(())
        }
        AssetAction::Resolve { dir, size, items } => {
            if !is_in_study_dir(&dir) {
                return Err(
                    "write assets inside a course's study folder, e.g. study/lessons/<lesson>/diagrams/assets"
                        .into(),
                );
            }
            if items.is_empty() {
                return Err("provide alias=spec items to resolve".into());
            }
            let mut pairs = Vec::with_capacity(items.len());
            let mut seen = std::collections::HashSet::new();
            for item in &items {
                let Some((alias, spec)) = item.split_once('=') else {
                    return Err(format!("bad asset {item:?}: want alias=spec").into());
                };
                let alias = alias.trim();
                let spec = spec.trim();
                if alias.is_empty() || spec.is_empty() || !fsutil::valid_name(alias) {
                    return Err(format!("bad asset {item:?}: want alias=spec").into());
                }
                if !seen.insert(alias.to_owned()) {
                    return Err(format!("duplicate asset alias {alias:?}").into());
                }
                let ext = Path::new(spec)
                    .extension()
                    .and_then(|e| e.to_str())
                    .map(|s| format!(".{}", s.to_ascii_lowercase()))
                    .filter(|e| matches!(e.as_str(), ".svg" | ".png" | ".jpg" | ".jpeg"))
                    .unwrap_or_else(|| ".svg".to_owned());
                pairs.push((alias.to_owned(), spec.to_owned(), ext));
            }
            std::fs::create_dir_all(&dir)?;
            let mut files = serde_json::Map::new();
            let mut credits = Vec::new();
            let mut errors = Vec::new();
            for chunk in pairs.chunks(8) {
                std::thread::scope(|scope| {
                    let mut handles = Vec::with_capacity(chunk.len());
                    for (alias, spec, ext) in chunk {
                        let out_path = dir.join(format!("{alias}{ext}"));
                        let cache_ref = &cache;
                        let dir_ref = &dir;
                        handles.push((
                            alias.as_str(),
                            out_path.clone(),
                            scope.spawn(move || {
                                match carrel_rs::assets::fetch(cache_ref, spec, &out_path, size) {
                                    Ok(res) => Ok((res, out_path)),
                                    Err(err) if err.contains(".png") => {
                                        let png_path = dir_ref.join(format!("{alias}.png"));
                                        carrel_rs::assets::fetch(cache_ref, spec, &png_path, size)
                                            .map(|res| (res, png_path))
                                    }
                                    Err(err) => Err(err),
                                }
                            }),
                        ));
                    }
                    for (alias, _, handle) in handles {
                        match handle.join() {
                            Ok(Ok((res, final_path))) => {
                                files.insert(
                                    alias.to_owned(),
                                    serde_json::Value::String(
                                        final_path.to_string_lossy().into_owned(),
                                    ),
                                );
                                if let Some(c) = res.credit {
                                    credits.push(c);
                                }
                            }
                            Ok(Err(err)) => errors.push(format!("{alias}: {err}")),
                            Err(_) => errors.push(format!("{alias}: worker panicked")),
                        }
                    }
                });
            }
            if !errors.is_empty() {
                return Err(errors.join("; ").into());
            }
            println!(
                "{}",
                serde_json::to_string_pretty(&serde_json::json!({
                    "files": files,
                    "credits": credits,
                }))?
            );
            Ok(())
        }
    }
}

pub(super) fn icon_command(args: &[String]) -> Result<(), Box<dyn std::error::Error>> {
    let cache = icons_cache_dir();
    if args.first().map(String::as_str) == Some("search") {
        let query = args[1..].join(" ");
        let matches = carrel_rs::icons::search(&cache, &query)?;
        if matches.is_empty() {
            println!("no icons found");
            return Ok(());
        }
        for m in matches {
            println!("{} — {}", m.spec, m.title);
        }
        return Ok(());
    }
    if args.len() != 2 {
        return Err("usage: carrel icon search <query> | carrel icon <spec> <out.svg>".into());
    }
    let out = PathBuf::from(&args[1]);
    if !is_in_study_dir(&out) {
        return Err(
            "write icons inside a course's study folder, e.g. study/lessons/<lesson>/diagrams/icons/<name>.svg"
                .into(),
        );
    }
    let msg = carrel_rs::icons::fetch(&cache, &args[0], &out)?;
    println!("{msg}");
    Ok(())
}
