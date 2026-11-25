//! Kilo Code's free pool and managed CLI (an OpenCode fork).

use crate::config::config_dir;
use std::path::{Path, PathBuf};

pub const KILO_AUTO_FREE: &str = "kilo/kilo-auto/free";

pub fn is_free_model(model: &str) -> bool {
    model.starts_with("kilo/")
        && (model == KILO_AUTO_FREE
            || model == "kilo/openrouter/free"
            || model.ends_with(":free")
            || model.ends_with("-free"))
}

pub fn free_first(models: &[String]) -> Vec<String> {
    let (mut auto, mut free, mut rest) = (Vec::new(), Vec::new(), Vec::new());
    for model in models {
        if model == KILO_AUTO_FREE {
            auto.push(model.clone());
        } else if is_free_model(model) {
            free.push(model.clone());
        } else {
            rest.push(model.clone());
        }
    }
    auto.extend(free);
    auto.extend(rest);
    auto
}

/// Port of Go's `PickKiloModel`: returns `want` if Kilo offers it and it is
/// not exhausted; otherwise falls back to `kilo/kilo-auto/free` or another
/// offered free model.
pub fn pick_model(bin: &Path, want: &str) -> String {
    if bin.as_os_str().is_empty() {
        return want.to_owned();
    }
    let list = super::opencode::live_models("kilo", bin);
    pick_model_from_list(&list, want)
}

pub fn pick_model_from_list(list: &[String], want: &str) -> String {
    if list.is_empty() {
        return if want.is_empty() {
            KILO_AUTO_FREE.to_owned()
        } else {
            want.to_owned()
        };
    }
    let has = |m: &str| list.iter().any(|item| item == m);
    if !want.is_empty() && has(want) && !super::fallback::model_exhausted("kilo", want) {
        return want.to_owned();
    }
    let mut tried = std::collections::HashSet::new();
    if !want.is_empty() {
        tried.insert(want.to_owned());
    }
    next_free_from_list(list, &tried).unwrap_or_else(|| want.to_owned())
}

pub fn next_free(bin: &Path, tried: &std::collections::HashSet<String>) -> Option<String> {
    let list = super::opencode::live_models("kilo", bin);
    next_free_from_list(&list, tried)
}

pub fn next_free_from_list(
    list: &[String],
    tried: &std::collections::HashSet<String>,
) -> Option<String> {
    let mut cands = vec![KILO_AUTO_FREE.to_owned()];
    for m in list {
        if is_free_model(m) {
            cands.push(m.clone());
        }
    }
    cands.into_iter().find(|m| {
        !tried.contains(m)
            && !super::fallback::model_exhausted("kilo", m)
            && (list.is_empty() || list.iter().any(|offered| offered == m))
    })
}

pub fn managed_path() -> Option<PathBuf> {
    let name = if cfg!(windows) { "kilo.exe" } else { "kilo" };
    Some(
        config_dir()
            .join("tools")
            .join("kilo")
            .join("bin")
            .join(name),
    )
}

pub fn is_managed(bin: &Path) -> bool {
    managed_path().is_some_and(|managed| super::opencode::paths_equal(bin, &managed))
}

#[cfg(test)]
mod tests {
    use super::{KILO_AUTO_FREE, free_first};

    #[test]
    fn free_models_come_first() {
        let models = [
            "paid/model".to_owned(),
            "kilo/other-free".to_owned(),
            KILO_AUTO_FREE.to_owned(),
        ];
        assert_eq!(free_first(&models)[0], KILO_AUTO_FREE);
        assert_eq!(free_first(&models)[1], "kilo/other-free");
    }
}

fn kilo_package() -> Result<String, String> {
    let arch = if cfg!(target_arch = "x86_64") {
        "x64"
    } else if cfg!(target_arch = "aarch64") {
        "arm64"
    } else {
        return Err(format!(
            "Kilo has no build for {}/{}",
            std::env::consts::OS,
            std::env::consts::ARCH
        ));
    };
    let os_name = if cfg!(windows) {
        "windows"
    } else if cfg!(target_os = "macos") {
        "darwin"
    } else if cfg!(target_os = "linux") {
        "linux"
    } else {
        return Err(format!("Kilo has no build for {}", std::env::consts::OS));
    };
    let mut pkg = format!("@kilocode/cli-{os_name}-{arch}");
    if os_name == "linux" {
        let musl = std::fs::read_dir("/lib")
            .ok()
            .into_iter()
            .flatten()
            .filter_map(Result::ok)
            .any(|e| {
                e.file_name()
                    .to_str()
                    .is_some_and(|n| n.starts_with("ld-musl-"))
            });
        if musl {
            pkg.push_str("-musl");
        }
    }
    Ok(pkg)
}

fn kilo_tarball(pkg: &str) -> Result<(String, String), String> {
    let url = format!("https://registry.npmjs.org/{pkg}/latest");
    let mut response = ureq::get(&url)
        .header("User-Agent", "carrel")
        .call()
        .map_err(|e| format!("cannot reach the npm registry: {e}"))?;
    let meta: serde_json::Value = response
        .body_mut()
        .read_json()
        .map_err(|_| format!("npm registry sent no download for {pkg}"))?;
    let version = meta
        .get("version")
        .and_then(|v| v.as_str())
        .unwrap_or_default()
        .to_owned();
    let tarball = meta
        .get("dist")
        .and_then(|d| d.get("tarball"))
        .and_then(|t| t.as_str())
        .unwrap_or_default()
        .to_owned();
    if tarball.is_empty() {
        return Err(format!("npm registry sent no download for {pkg}"));
    }
    Ok((tarball, version))
}

fn untar_package_bin(
    archive: &std::path::Path,
    prefix: &str,
    dest: &std::path::Path,
) -> Result<(), String> {
    let file = std::fs::File::open(archive).map_err(|e| e.to_string())?;
    let gz = flate2::read::GzDecoder::new(file);
    let mut tar = tar::Archive::new(gz);
    let mut count = 0usize;
    for entry in tar
        .entries()
        .map_err(|e| format!("the download is not a valid archive: {e}"))?
    {
        let mut entry = entry.map_err(|e| format!("the download is not a valid archive: {e}"))?;
        if !entry.header().entry_type().is_file() {
            continue;
        }
        let Ok(raw_path) = entry.path() else {
            continue;
        };
        let normalized = raw_path
            .to_string_lossy()
            .replace('\\', "/")
            .trim_start_matches("./")
            .to_owned();
        let Some(rel) = normalized.strip_prefix(prefix) else {
            continue;
        };
        if rel.is_empty() || crate::fsutil::check_rel(rel).is_err() {
            continue;
        }
        let out_path = dest.join(rel);
        if let Some(parent) = out_path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let mut out = std::fs::File::create(&out_path).map_err(|e| e.to_string())?;
        std::io::copy(&mut entry, &mut out).map_err(|e| e.to_string())?;
        count += 1;
    }
    if count == 0 {
        return Err(format!("the archive has no {prefix} folder"));
    }
    Ok(())
}

/// Download and unpack Kilo CLI into a specific managed `bin/<exe>` path.
pub fn install_kilo_in(
    dest: &std::path::Path,
    fetch: &dyn Fn(&std::path::Path) -> Result<(), String>,
    version_check: &dyn Fn(&std::path::Path) -> String,
    log: &dyn Fn(&str),
) -> Result<std::path::PathBuf, String> {
    let _guard = super::opencode::install_lock();
    let bin_dir = dest
        .parent()
        .ok_or_else(|| "no folder for Carrel's tools".to_owned())?;
    let base_dir = bin_dir.parent().unwrap_or(bin_dir);
    std::fs::create_dir_all(base_dir).map_err(|e| e.to_string())?;
    let archive = base_dir.join("kilo.tgz.part");
    let _ = std::fs::remove_file(&archive);
    if let Err(error) = fetch(&archive) {
        let _ = std::fs::remove_file(&archive);
        return Err(error);
    }
    log("Unpacking Kilo");
    let tmp = base_dir.join("bin.new");
    let _ = std::fs::remove_dir_all(&tmp);
    let unpack_res = untar_package_bin(&archive, "package/bin/", &tmp);
    let _ = std::fs::remove_file(&archive);
    if let Err(error) = unpack_res {
        let _ = std::fs::remove_dir_all(&tmp);
        return Err(error);
    }
    let exe_name = if cfg!(windows) { "kilo.exe" } else { "kilo" };
    let unpacked_exe = tmp.join(exe_name);
    if !unpacked_exe.is_file() {
        let _ = std::fs::remove_dir_all(&tmp);
        return Err(format!("the Kilo download has no {exe_name}"));
    }
    super::opencode::set_executable_perms(&unpacked_exe)?;
    let old = base_dir.join("bin.old");
    let _ = std::fs::remove_dir_all(&old);
    if bin_dir.exists()
        && let Err(error) = std::fs::rename(bin_dir, &old)
    {
        let _ = std::fs::remove_dir_all(&tmp);
        return Err(format!(
            "cannot replace the installed Kilo (is it running?): {error}"
        ));
    }
    if let Err(error) = std::fs::rename(&tmp, bin_dir) {
        if old.exists() {
            let _ = std::fs::rename(&old, bin_dir);
        }
        let _ = std::fs::remove_dir_all(&tmp);
        return Err(error.to_string());
    }
    let _ = std::fs::remove_dir_all(&old);
    let version = version_check(dest);
    if version.is_empty() {
        return Err(format!(
            "Kilo was downloaded but does not start ({})",
            dest.display()
        ));
    }
    log(&format!("Kilo {version} installed"));
    Ok(dest.to_path_buf())
}

/// Download and install the managed Kilo CLI into Carrel's tools folder.
pub fn install_kilo(log: &dyn Fn(&str)) -> Result<std::path::PathBuf, String> {
    let dest = managed_path().ok_or_else(|| "no folder for Carrel's tools".to_owned())?;
    let pkg = kilo_package()?;
    let (url, version) = kilo_tarball(&pkg)?;
    let name = format!("Kilo {version}");
    install_kilo_in(
        &dest,
        &|archive| super::opencode::download_streaming(&name, &url, archive, log),
        &super::detect::version,
        log,
    )
}

#[cfg(test)]
mod installer_tests {
    use super::*;
    use std::sync::Mutex;

    #[test]
    fn install_kilo_unpacks_tarball_and_rejects_traversal() {
        let tmp = tempfile::tempdir().unwrap();
        let exe_name = if cfg!(windows) { "kilo.exe" } else { "kilo" };
        let dest = tmp.path().join("bin").join(exe_name);
        let logs = Mutex::new(Vec::new());
        install_kilo_in(
            &dest,
            &|archive| {
                let file = std::fs::File::create(archive).unwrap();
                let gz = flate2::write::GzEncoder::new(file, flate2::Compression::default());
                let mut builder = tar::Builder::new(gz);
                let mut hdr = tar::Header::new_gnu();
                let data = b"fake-kilo";
                hdr.set_size(data.len() as u64);
                hdr.set_mode(0o755);
                hdr.set_cksum();
                builder
                    .append_data(&mut hdr, format!("package/bin/{exe_name}"), &data[..])
                    .unwrap();
                builder.into_inner().unwrap().finish().unwrap();
                Ok(())
            },
            &|_| "2.0.0".to_owned(),
            &|msg| logs.lock().unwrap().push(msg.to_owned()),
        )
        .unwrap();

        assert_eq!(std::fs::read(&dest).unwrap(), b"fake-kilo");
        assert!(
            logs.lock()
                .unwrap()
                .iter()
                .any(|m| m == "Kilo 2.0.0 installed")
        );
    }
}
