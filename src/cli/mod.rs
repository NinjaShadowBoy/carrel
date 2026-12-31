//! Command-line argument parsing and dispatch.

mod assets;
mod commands;
mod serve;
#[cfg(test)]
mod tests;

use assets::{AssetAction, asset_command, icon_command};
use carrel_rs::{doctor, visual};
use clap::{Parser, Subcommand};
use commands::{
    grade_command, merge_command, pages_command, pending_command, recompute_command,
    sandbox_command, search_command, tools_command, update_command, validate_command,
};
use serve::{ServeArgs, serve_command};
use std::path::PathBuf;

#[derive(Parser)]
pub(super) struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
pub(super) enum VisualAction {
    Guide { names: Vec<String> },
}

#[derive(Subcommand)]
pub(super) enum Commands {
    Serve {
        #[arg(long)]
        library: Option<PathBuf>,
        /// Boot without opening a library (skips recent_libraries fallback)
        #[arg(long, conflicts_with = "library")]
        no_library: bool,
        #[arg(long, default_value_t = 4517)]
        port: u16,
        #[arg(long)]
        web_dir: Option<PathBuf>,
        /// Do not open the app page in the browser
        #[arg(long)]
        no_browser: bool,
        #[arg(long)]
        lan: bool,
        #[arg(long, default_value_t = 0)]
        lan_port: u16,
        #[arg(long, default_value = "")]
        lan_bind: String,
    },
    Render {
        #[arg(long)]
        validate: Option<PathBuf>,
        #[arg(long)]
        lang: Option<String>,
        files: Vec<PathBuf>,
    },
    Crop {
        #[arg(long = "box")]
        box_arg: Option<String>,
        #[arg(long)]
        auto: bool,
        #[arg(long, default_value_t = 200)]
        dpi: i32,
        course: PathBuf,
        pdf_rel: String,
        page: i32,
        out_base: PathBuf,
    },
    Guide {
        names: Vec<String>,
    },
    /// Search, fetch and resolve drawings (bio:, servier:, wiki:, elec: and more).
    Asset {
        #[command(subcommand)]
        action: AssetAction,
    },
    /// `icon search <query>` or `icon <spec> <out.svg>` for tech logos and icons.
    Icon {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    Visual {
        #[command(subcommand)]
        action: VisualAction,
    },
    Validate {
        course: PathBuf,
    },
    Recompute {
        course: PathBuf,
    },
    Pending {
        course: PathBuf,
    },
    Grade {
        course: PathBuf,
        attempt: String,
        file: PathBuf,
    },
    Glossary {
        #[command(subcommand)]
        action: MergeAction,
    },
    Bank {
        #[command(subcommand)]
        action: MergeAction,
    },
    Search {
        course: PathBuf,
        query: String,
        #[arg(long, default_value = "5")]
        k: std::num::NonZeroUsize,
        #[arg(long)]
        lessons: bool,
    },
    Pages {
        course: PathBuf,
        file: String,
        range: String,
    },
    Tools {
        #[command(subcommand)]
        action: ToolsAction,
    },
    Sandbox {
        #[command(subcommand)]
        action: SandboxAction,
    },
    /// Check GitHub Releases for a newer Carrel version and print download/checksum info.
    Update,
    Doctor,
    Version,
}

#[derive(Subcommand)]
pub(super) enum SandboxAction {
    /// Show container runtime and cached preset image status.
    Status,
    /// Pull one compiled preset OCI image (python, sql, c-gcc, rust, java-jdk, elixir, cpp, javascript, typescript, go, bash, php, ruby, csharp).
    Pull { preset: String },
}

#[derive(Subcommand)]
pub(super) enum ToolsAction {
    /// Show status of external tools (D2, PlantUML, PDF).
    Status,
    /// Install managed external tools (all, d2, plantuml, pdf).
    Install { targets: Vec<String> },
}

#[derive(Subcommand)]
pub(super) enum MergeAction {
    Add { course: PathBuf, file: PathBuf },
}

pub(super) fn version_output() -> &'static str {
    env!("CARREL_VERSION")
}

pub(super) fn is_version_alias(arg: &std::ffi::OsStr) -> bool {
    arg == std::ffi::OsStr::new("--version") || arg == std::ffi::OsStr::new("-v")
}

pub(super) fn normalize_cli_args(mut args: Vec<std::ffi::OsString>) -> Vec<std::ffi::OsString> {
    let insert_serve = match args.get(1).and_then(|s| s.to_str()) {
        None => true,
        Some(first) => {
            first.starts_with('-') && !matches!(first, "-h" | "--help" | "-V" | "--version" | "-v")
        }
    };
    if insert_serve {
        args.insert(1, std::ffi::OsString::from("serve"));
    }
    args
}

/// `lessons/<id>/diagrams` is found from any folder once the course is known.
fn in_course(file: PathBuf, course: Option<&std::path::Path>) -> PathBuf {
    let Some(course) = course.filter(|_| file.is_relative() && !file.exists()) else {
        return file;
    };
    [course.join("study").join(&file), course.join(&file)]
        .into_iter()
        .find(|path| path.exists())
        .unwrap_or(file)
}

pub async fn run() -> Result<(), Box<dyn std::error::Error>> {
    carrel_rs::server::init_tracing();

    let args = normalize_cli_args(std::env::args_os().collect());
    if args.get(1).is_some_and(|arg| is_version_alias(arg)) {
        println!("{}", version_output());
        return Ok(());
    }
    let cli = Cli::parse_from(args);
    match cli.command {
        Commands::Serve {
            library,
            no_library,
            port,
            web_dir,
            no_browser,
            lan,
            lan_port,
            lan_bind,
        } => {
            serve_command(ServeArgs {
                library,
                no_library,
                port,
                web_dir,
                no_browser,
                lan,
                lan_port,
                lan_bind,
            })
            .await
        }
        Commands::Render {
            validate,
            lang,
            files,
        } => {
            use std::io::Write;
            let files: Vec<PathBuf> = files
                .into_iter()
                .map(|file| in_course(file, validate.as_deref()))
                .collect();
            visual::render_command(&files, lang.as_deref())?;
            if let Some(course_dir) = validate {
                let flag = validate_command(&course_dir);
                let _ = std::io::stdout().flush();
                if flag != 0 {
                    std::process::exit(flag);
                }
            }
            Ok(())
        }
        Commands::Crop {
            box_arg,
            auto,
            dpi,
            course,
            pdf_rel,
            page,
            out_base,
        } => visual::crop_command(
            &course,
            &pdf_rel,
            page,
            &out_base,
            box_arg.as_deref(),
            auto,
            dpi,
        )
        .map_err(Into::into),
        Commands::Asset { action } => asset_command(action),
        Commands::Icon { args } => icon_command(&args),
        Commands::Guide { names }
        | Commands::Visual {
            action: VisualAction::Guide { names },
        } => {
            let names = if names.is_empty() {
                vec!["all".to_owned()]
            } else {
                names
            };
            for name in names {
                println!("{}", visual::guide(&name)?);
            }
            Ok(())
        }
        Commands::Validate { course } => {
            use std::io::Write;
            let flag = validate_command(&course);
            let _ = std::io::stdout().flush();
            std::process::exit(flag);
        }
        Commands::Recompute { course } => {
            use std::io::Write;
            let flag = recompute_command(&course);
            let _ = std::io::stdout().flush();
            std::process::exit(flag);
        }
        Commands::Pending { course } => {
            use std::io::Write;
            let flag = pending_command(&course);
            let _ = std::io::stdout().flush();
            std::process::exit(flag);
        }
        Commands::Grade {
            course,
            attempt,
            file,
        } => {
            use std::io::Write;
            let flag = grade_command(&course, &attempt, &file);
            let _ = std::io::stdout().flush();
            std::process::exit(flag);
        }
        Commands::Glossary { action } => {
            use std::io::Write;
            let MergeAction::Add { course, file } = action;
            let flag = merge_command(&course, "glossary", &file.to_string_lossy());
            let _ = std::io::stdout().flush();
            std::process::exit(flag);
        }
        Commands::Bank { action } => {
            use std::io::Write;
            let MergeAction::Add { course, file } = action;
            let flag = merge_command(&course, "bank", &file.to_string_lossy());
            let _ = std::io::stdout().flush();
            std::process::exit(flag);
        }
        Commands::Search {
            course,
            query,
            k,
            lessons,
        } => {
            use std::io::Write;
            let flag = search_command(&course, &query, k.get(), lessons);
            let _ = std::io::stdout().flush();
            std::process::exit(flag);
        }
        Commands::Pages {
            course,
            file,
            range,
        } => {
            use std::io::Write;
            let flag = pages_command(&course, &file, &range);
            let _ = std::io::stdout().flush();
            std::process::exit(flag);
        }
        Commands::Tools { action } => tools_command(action),
        Commands::Sandbox { action } => sandbox_command(action),
        Commands::Update => update_command(),
        Commands::Doctor => {
            use std::io::Write;
            let flag = doctor::command();
            let _ = std::io::stdout().flush();
            std::process::exit(flag);
        }
        Commands::Version => {
            println!("{}", version_output());
            Ok(())
        }
    }
}
