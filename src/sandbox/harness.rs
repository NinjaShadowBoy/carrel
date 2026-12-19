//! Hardened OCI argv builder, in-memory stdin tar packer, and nonce-framed
//! result parser for sandboxed practical exam runs.

use super::presets::PresetSpec;
use super::{ExecResult, SandboxError};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fmt::Write as _;
use tar::{Builder, Header};

pub const MAX_CODE_BYTES: usize = 64 * 1024;
pub const MAX_OUTPUT_BYTES: usize = 64 * 1024;
pub const RESULT_MARKER_PREFIX: &str = "__CARREL_RESULT_";

/// One normalized test case extracted from `q.sample_tests` or `q.tests`.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct NormalizedTestCase {
    pub name: String,
    #[serde(default)]
    pub mode: String, // "unit" | "io" | "sql"
    #[serde(default)]
    pub code: String,
    #[serde(default)]
    pub stdin: String,
    #[serde(default)]
    pub expected: String,
    #[serde(default)]
    pub schema: String,
    #[serde(default)]
    pub seed: String,
    #[serde(default)]
    pub ordered: bool,
    #[serde(default = "default_weight")]
    pub weight: f64,
}

fn default_weight() -> f64 {
    1.0
}

fn normalize_weight(raw: Option<f64>) -> f64 {
    match raw {
        Some(w) if w.is_finite() && w > 0.0 => w,
        _ => 1.0,
    }
}

fn hex_random(bytes: usize) -> Result<String, SandboxError> {
    let mut buf = vec![0u8; bytes];
    getrandom::fill(&mut buf)
        .map_err(|e| SandboxError::Internal(format!("random generation failed: {e}")))?;
    let mut out = String::with_capacity(bytes * 2);
    for b in buf {
        let _ = write!(out, "{b:02x}");
    }
    Ok(out)
}

/// 128-bit cryptographic nonce rendered as 32 lowercase hex characters.
pub fn generate_nonce() -> Result<String, SandboxError> {
    hex_random(16)
}

/// Randomized container name so timeout watchdogs kill only the intended run.
pub fn generate_container_name() -> Result<String, SandboxError> {
    Ok(format!("carrel-run-{}", hex_random(8)?))
}

/// Exact marker prefix expected on the single genuine result line.
pub fn result_marker(nonce: &str) -> String {
    format!("{RESULT_MARKER_PREFIX}{nonce}__:")
}

/// Normalize flexible JSON test definitions from `bank.json` (`sample_tests` / `tests`).
pub fn normalize_tests(preset_id: &str, raw: &Value) -> Vec<NormalizedTestCase> {
    match raw {
        Value::String(s) if !s.trim().is_empty() => vec![NormalizedTestCase {
            name: "test_1".to_owned(),
            mode: if preset_id == "sql" { "sql" } else { "unit" }.to_owned(),
            code: s.clone(),
            weight: 1.0,
            ..NormalizedTestCase::default()
        }],
        Value::Array(items) => items
            .iter()
            .enumerate()
            .filter_map(|(i, item)| parse_case_value(preset_id, i, item, "", "", false))
            .collect(),
        Value::Object(map) => {
            let schema = map
                .get("schema")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned();
            let seed = map
                .get("seed")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned();
            let ordered = map.get("ordered").and_then(Value::as_bool).unwrap_or(false);
            if let Some(cases) = map.get("cases").and_then(Value::as_array) {
                cases
                    .iter()
                    .enumerate()
                    .filter_map(|(i, item)| {
                        parse_case_value(preset_id, i, item, &schema, &seed, ordered)
                    })
                    .collect()
            } else {
                parse_case_value(preset_id, 0, raw, &schema, &seed, ordered)
                    .into_iter()
                    .collect()
            }
        }
        _ => Vec::new(),
    }
}

fn parse_case_value(
    preset_id: &str,
    index: usize,
    item: &Value,
    default_schema: &str,
    default_seed: &str,
    default_ordered: bool,
) -> Option<NormalizedTestCase> {
    let default_name = format!("case_{}", index + 1);
    match item {
        Value::String(s) if !s.trim().is_empty() => Some(NormalizedTestCase {
            name: default_name,
            mode: if preset_id == "sql" { "sql" } else { "unit" }.to_owned(),
            code: s.clone(),
            schema: default_schema.to_owned(),
            seed: default_seed.to_owned(),
            ordered: default_ordered,
            weight: 1.0,
            ..NormalizedTestCase::default()
        }),
        Value::Object(map) => {
            let name = map
                .get("name")
                .and_then(Value::as_str)
                .filter(|s| !s.trim().is_empty())
                .unwrap_or(&default_name)
                .to_owned();
            let weight = normalize_weight(map.get("weight").and_then(Value::as_f64));
            let schema = map
                .get("schema")
                .and_then(Value::as_str)
                .unwrap_or(default_schema)
                .to_owned();
            let seed = map
                .get("seed")
                .and_then(Value::as_str)
                .unwrap_or(default_seed)
                .to_owned();
            let ordered = map
                .get("ordered")
                .and_then(Value::as_bool)
                .unwrap_or(default_ordered);
            let stdin = map
                .get("stdin")
                .or_else(|| map.get("input"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned();
            let expected = map
                .get("expected")
                .or_else(|| map.get("stdout"))
                .map(|v| match v {
                    Value::String(s) => s.clone(),
                    other => other.to_string(),
                })
                .unwrap_or_default();
            let code = map
                .get("code")
                .or_else(|| map.get("test"))
                .or_else(|| map.get("assert"))
                .or_else(|| map.get("query"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned();
            let mode = if let Some(m) = map.get("mode").and_then(Value::as_str) {
                m.to_owned()
            } else if preset_id == "sql" {
                "sql".to_owned()
            } else if !code.trim().is_empty() && stdin.is_empty() && !map.contains_key("expected") {
                "unit".to_owned()
            } else if map.contains_key("stdin")
                || map.contains_key("input")
                || map.contains_key("expected")
                || map.contains_key("stdout")
            {
                "io".to_owned()
            } else {
                "unit".to_owned()
            };
            Some(NormalizedTestCase {
                name,
                mode,
                code,
                stdin,
                expected,
                schema,
                seed,
                ordered,
                weight,
            })
        }
        _ => None,
    }
}

/// Build the hardened OCI `run` argv array. Never invokes a host shell and
/// never mounts any host directory (`-v`, `--volume`, `--mount` are forbidden).
pub fn build_run_args(spec: &PresetSpec, container_name: &str) -> Vec<String> {
    let mem_arg = format!("--memory={}", spec.memory);
    let swap_arg = format!("--memory-swap={}", spec.memory);
    let pids_arg = format!("--pids-limit={}", spec.pids_limit);
    let bootstrap = match spec.id {
        "python" | "sql" => "tar -xf - -C /work && python3 -I /work/__carrel_runner.py",
        "c-gcc" => "tar -xf - -C /work && sh /work/__carrel_run.sh",
        "rust" => "tar -xf - -C /work && sh /work/__carrel_run.sh",
        "java-jdk" => "tar -xf - -C /work && sh /work/__carrel_run.sh",
        "elixir" => "tar -xf - -C /work && elixir /work/__carrel_runner.exs",
        _ => "exit 2",
    };

    vec![
        "run".to_owned(),
        "-i".to_owned(),
        "--rm".to_owned(),
        "--name".to_owned(),
        container_name.to_owned(),
        "--network=none".to_owned(),
        "--read-only".to_owned(),
        "--cap-drop=ALL".to_owned(),
        "--security-opt=no-new-privileges:true".to_owned(),
        "--user=65534:65534".to_owned(),
        pids_arg,
        mem_arg,
        swap_arg,
        "--cpus=1.0".to_owned(),
        "--tmpfs".to_owned(),
        "/work:rw,nosuid,nodev,size=128m".to_owned(),
        "--workdir".to_owned(),
        "/work".to_owned(),
        "--env".to_owned(),
        "HOME=/work".to_owned(),
        "--env".to_owned(),
        "PATH=/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin".to_owned(),
        spec.image.to_owned(),
        "/bin/sh".to_owned(),
        "-c".to_owned(),
        bootstrap.to_owned(),
    ]
}

fn append_file(
    builder: &mut Builder<Vec<u8>>,
    name: &str,
    content: &[u8],
) -> Result<(), SandboxError> {
    let mut header = Header::new_gnu();
    header.set_size(content.len() as u64);
    header.set_mode(0o644);
    header.set_mtime(0);
    header.set_cksum();
    builder
        .append_data(&mut header, name, content)
        .map_err(|e| SandboxError::Internal(format!("tar pack {name}: {e}")))
}

/// Pack student code and generated test harness into an in-memory tar archive
/// piped directly to container stdin (zero host bind mounts).
pub fn build_input_tar(
    spec: &PresetSpec,
    code: &str,
    tests: &[NormalizedTestCase],
    nonce: &str,
) -> Result<Vec<u8>, SandboxError> {
    if code.len() > MAX_CODE_BYTES {
        return Err(SandboxError::CodeTooLarge {
            size: code.len(),
            limit: MAX_CODE_BYTES,
        });
    }
    let mut builder = Builder::new(Vec::new());
    append_file(&mut builder, spec.source_file, code.as_bytes())?;

    let marker = result_marker(nonce);
    match spec.id {
        "python" => {
            let cases_json = serde_json::to_string(tests)
                .map_err(|e| SandboxError::Internal(format!("serialize tests: {e}")))?;
            append_file(&mut builder, "__carrel_tests.json", cases_json.as_bytes())?;
            append_file(
                &mut builder,
                "__carrel_runner.py",
                python_runner(&marker).as_bytes(),
            )?;
        }
        "sql" => {
            let cases_json = serde_json::to_string(tests)
                .map_err(|e| SandboxError::Internal(format!("serialize tests: {e}")))?;
            append_file(&mut builder, "__carrel_tests.json", cases_json.as_bytes())?;
            append_file(
                &mut builder,
                "__carrel_runner.py",
                sql_runner(&marker).as_bytes(),
            )?;
        }
        "c-gcc" => {
            let (sh, extra) = c_runner(tests, &marker);
            append_file(&mut builder, "__carrel_run.sh", sh.as_bytes())?;
            for (name, content) in extra {
                append_file(&mut builder, &name, content.as_bytes())?;
            }
        }
        "rust" => {
            let (sh, extra) = rust_runner(code, tests, &marker);
            append_file(&mut builder, "__carrel_run.sh", sh.as_bytes())?;
            for (name, content) in extra {
                append_file(&mut builder, &name, content.as_bytes())?;
            }
        }
        "java-jdk" => {
            let (sh, extra) = java_runner(tests, &marker);
            append_file(&mut builder, "__carrel_run.sh", sh.as_bytes())?;
            for (name, content) in extra {
                append_file(&mut builder, &name, content.as_bytes())?;
            }
        }
        "elixir" => {
            let script = elixir_runner(tests, &marker);
            append_file(&mut builder, "__carrel_runner.exs", script.as_bytes())?;
        }
        other => return Err(SandboxError::InvalidPreset(other.to_owned())),
    }

    builder
        .into_inner()
        .map_err(|e| SandboxError::Internal(format!("finalize tar: {e}")))
}

/// Parse ONLY the result line carrying the exact 128-bit nonce marker.
/// Forged student stdout lines with a missing or mismatched nonce are ignored.
pub fn parse_nonce_result(stdout: &str, nonce: &str) -> Option<ExecResult> {
    let marker = result_marker(nonce);
    let mut parsed = None;
    for line in stdout.lines() {
        if let Some(json_part) = line.strip_prefix(&marker)
            && let Ok(result) = serde_json::from_str::<ExecResult>(json_part.trim())
        {
            parsed = Some(result);
        }
    }
    parsed
}

/// Truncate diagnostic text cleanly to at most `limit` bytes on a UTF-8 boundary.
pub fn truncate_bytes(input: &str, limit: usize) -> String {
    if input.len() <= limit {
        return input.to_owned();
    }
    let mut end = limit;
    while end > 0 && !input.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}...[truncated]", &input[..end])
}

fn json_str(s: &str) -> String {
    serde_json::to_string(s).unwrap_or_else(|_| "\"\"".to_owned())
}

fn sh_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\"'\"'"))
}

fn python_runner(marker: &str) -> String {
    format!(
        r#"import io, json, os, subprocess, sys, time, traceback, contextlib
MARKER = {marker}
MAX_OUT = {max_out}
t0 = time.monotonic()
with open("/work/__carrel_tests.json", "r", encoding="utf-8") as f:
    tests = json.load(f)
with open("/work/solution.py", "r", encoding="utf-8") as f:
    src = f.read()
try:
    code_obj = compile(src, "solution.py", "exec")
except SyntaxError as e:
    err = f"{{e.__class__.__name__}}: {{e}}"
    print(MARKER + json.dumps({{"preset":"python","status":"compile_error","duration_ms":int((time.monotonic()-t0)*1000),"compile_stderr":err[:MAX_OUT],"cases":[]}}), flush=True)
    sys.exit(0)
cases = []
for t in tests:
    name = t.get("name", "case")
    weight = float(t.get("weight", 1.0) or 1.0)
    mode = t.get("mode", "unit")
    if mode == "io":
        try:
            p = subprocess.run([sys.executable, "-I", "/work/solution.py"], input=t.get("stdin",""), text=True, capture_output=True, timeout=5)
            actual = p.stdout.replace("\r\n","\n").strip()
            expected = t.get("expected","").replace("\r\n","\n").strip()
            passed = (p.returncode == 0 and actual == expected)
            cases.append({{"name":name,"passed":passed,"expected":expected[:MAX_OUT],"actual":actual[:MAX_OUT],"stderr":(p.stderr[:MAX_OUT] or None),"weight":weight}})
        except Exception as e:
            cases.append({{"name":name,"passed":False,"stderr":str(e)[:MAX_OUT],"weight":weight}})
    else:
        ns = {{"__name__":"__carrel_solution__"}}
        stderr_buf = io.StringIO()
        stdout_buf = io.StringIO()
        try:
            with contextlib.redirect_stdout(stdout_buf), contextlib.redirect_stderr(stderr_buf):
                exec(code_obj, ns)
                exec(t.get("code",""), ns)
            cases.append({{"name":name,"passed":True,"weight":weight}})
        except AssertionError as e:
            cases.append({{"name":name,"passed":False,"stderr":(str(e) or "AssertionError")[:MAX_OUT],"weight":weight}})
        except Exception:
            cases.append({{"name":name,"passed":False,"stderr":traceback.format_exc()[-MAX_OUT:],"weight":weight}})
print(MARKER + json.dumps({{"preset":"python","status":"ok","duration_ms":int((time.monotonic()-t0)*1000),"cases":cases}}), flush=True)
"#,
        marker = json_str(marker),
        max_out = MAX_OUTPUT_BYTES
    )
}

fn sql_runner(marker: &str) -> String {
    format!(
        r#"import json, sqlite3, sys, time
MARKER = {marker}
MAX_OUT = {max_out}
t0 = time.monotonic()
with open("/work/__carrel_tests.json", "r", encoding="utf-8") as f:
    tests = json.load(f)
with open("/work/solution.sql", "r", encoding="utf-8") as f:
    student_sql = f.read().strip()
def norm_rows(rows):
    return [tuple(None if v is None else str(v) for v in r) for r in rows]
cases = []
for t in tests:
    name = t.get("name", "case")
    weight = float(t.get("weight", 1.0) or 1.0)
    ordered = bool(t.get("ordered", False))
    try:
        conn = sqlite3.connect(":memory:")
        if t.get("schema"):
            conn.executescript(t["schema"])
        if t.get("seed"):
            conn.executescript(t["seed"])
        cur = conn.execute(student_sql)
        got = norm_rows(cur.fetchall())
        expected_raw = t.get("expected", "")
        if t.get("code"):
            exp_cur = conn.execute(t["code"])
            want = norm_rows(exp_cur.fetchall())
        elif expected_raw.strip().startswith("["):
            parsed = json.loads(expected_raw)
            want = [tuple(None if v is None else str(v) for v in r) for r in parsed]
        else:
            want = [tuple(c.strip() for c in line.split("|")) for line in expected_raw.strip().splitlines() if line.strip()]
        passed = (got == want) if ordered else (sorted(got, key=lambda r: [("" if x is None else x) for x in r]) == sorted(want, key=lambda r: [("" if x is None else x) for x in r]))
        cases.append({{"name":name,"passed":passed,"expected":json.dumps(want)[:MAX_OUT],"actual":json.dumps(got)[:MAX_OUT],"weight":weight}})
        conn.close()
    except Exception as e:
        cases.append({{"name":name,"passed":False,"stderr":str(e)[:MAX_OUT],"weight":weight}})
print(MARKER + json.dumps({{"preset":"sql","status":"ok","duration_ms":int((time.monotonic()-t0)*1000),"cases":cases}}), flush=True)
"#,
        marker = json_str(marker),
        max_out = MAX_OUTPUT_BYTES
    )
}

fn c_runner(tests: &[NormalizedTestCase], marker: &str) -> (String, Vec<(String, String)>) {
    let mut extra = Vec::new();
    let is_io = tests.iter().all(|t| t.mode == "io");
    let mut sh = String::new();
    if is_io && !tests.is_empty() {
        sh.push_str(
            "if ! gcc -std=c11 -Wall -Wextra -O1 -fsanitize=undefined /work/solution.c -o /work/app 2>/work/compile.err; then\n",
        );
        sh.push_str(&format!(
            "  printf '%s{{\"preset\":\"c-gcc\",\"status\":\"compile_error\",\"duration_ms\":0,\"compile_stderr\":' {}\n",
            sh_quote(marker)
        ));
        sh.push_str("  printf '\"%s\"' \"$(head -c 4096 /work/compile.err | sed 's/\\\\/\\\\\\\\/g; s/\"/\\\\\"/g' | tr '\\n' ' ')\"\n");
        sh.push_str("  printf ',\"cases\":[]}\\n'\n  exit 0\nfi\n");
        emit_io_shell_cases(&mut sh, "c-gcc", "/work/app", tests, marker, &mut extra);
    } else {
        let mut driver = String::from("#include <stdio.h>\n#include <stdlib.h>\n");
        for (i, t) in tests.iter().enumerate() {
            let _ = writeln!(
                driver,
                "static int carrel_test_{i}(void) {{\n{}\n  return 1;\n}}",
                t.code
            );
        }
        driver.push_str("int main(void) {\n");
        let _ = writeln!(
            driver,
            "  printf(\"%s{{\\\"preset\\\":\\\"c-gcc\\\",\\\"status\\\":\\\"ok\\\",\\\"duration_ms\\\":0,\\\"cases\\\":[\", {});",
            json_str(marker)
        );
        for (i, t) in tests.iter().enumerate() {
            let sep = if i == 0 { "" } else { "," };
            let _ = writeln!(
                driver,
                "  {{ int ok = carrel_test_{i}(); printf(\"{sep}{{\\\"name\\\":{},\\\"passed\\\":%s,\\\"weight\\\":{}}}\", ok ? \"true\" : \"false\"); }}",
                json_str(&t.name).replace('"', "\\\""),
                t.weight
            );
        }
        driver.push_str("  printf(\"]}}\\n\");\n  return 0;\n}\n");
        extra.push(("__carrel_driver.c".to_owned(), driver));
        sh.push_str(
            "if ! gcc -std=c11 -Wall -Wextra -O1 -fsanitize=undefined /work/solution.c /work/__carrel_driver.c -o /work/app 2>/work/compile.err; then\n",
        );
        sh.push_str(&format!(
            "  printf '%s{{\"preset\":\"c-gcc\",\"status\":\"compile_error\",\"duration_ms\":0,\"compile_stderr\":' {}\n",
            sh_quote(marker)
        ));
        sh.push_str("  printf '\"%s\"' \"$(head -c 4096 /work/compile.err | sed 's/\\\\/\\\\\\\\/g; s/\"/\\\\\"/g' | tr '\\n' ' ')\"\n");
        sh.push_str("  printf ',\"cases\":[]}\\n'\n  exit 0\nfi\n/work/app\n");
    }
    (sh, extra)
}

fn rust_runner(
    code: &str,
    tests: &[NormalizedTestCase],
    marker: &str,
) -> (String, Vec<(String, String)>) {
    let mut extra = Vec::new();
    let mut sh = String::new();
    let is_io = tests.iter().all(|t| t.mode == "io");
    if is_io && !tests.is_empty() {
        sh.push_str(
            "if ! rustc --edition=2021 -O /work/solution.rs -o /work/app 2>/work/compile.err; then\n",
        );
        sh.push_str(&format!(
            "  printf '%s{{\"preset\":\"rust\",\"status\":\"compile_error\",\"duration_ms\":0,\"compile_stderr\":' {}\n",
            sh_quote(marker)
        ));
        sh.push_str("  printf '\"%s\"' \"$(head -c 4096 /work/compile.err | sed 's/\\\\/\\\\\\\\/g; s/\"/\\\\\"/g' | tr '\\n' ' ')\"\n");
        sh.push_str("  printf ',\"cases\":[]}\\n'\n  exit 0\nfi\n");
        emit_io_shell_cases(&mut sh, "rust", "/work/app", tests, marker, &mut extra);
    } else {
        let mut combined = String::from(code);
        combined.push_str("\n#[cfg(test)]\nmod __carrel_tests {\n  use super::*;\n");
        for (i, t) in tests.iter().enumerate() {
            let _ = writeln!(
                combined,
                "  #[test]\n  fn carrel_case_{i}() {{\n{}\n  }}",
                t.code
            );
        }
        combined.push_str("}\n");
        extra.push(("__carrel_crate.rs".to_owned(), combined));
        sh.push_str(
            "if ! rustc --edition=2021 --test /work/__carrel_crate.rs -o /work/app 2>/work/compile.err; then\n",
        );
        sh.push_str(&format!(
            "  printf '%s{{\"preset\":\"rust\",\"status\":\"compile_error\",\"duration_ms\":0,\"compile_stderr\":' {}\n",
            sh_quote(marker)
        ));
        sh.push_str("  printf '\"%s\"' \"$(head -c 4096 /work/compile.err | sed 's/\\\\/\\\\\\\\/g; s/\"/\\\\\"/g' | tr '\\n' ' ')\"\n");
        sh.push_str("  printf ',\"cases\":[]}\\n'\n  exit 0\nfi\n");
        let _ = writeln!(
            sh,
            "printf '%s{{\"preset\":\"rust\",\"status\":\"ok\",\"duration_ms\":0,\"cases\":[' {}",
            sh_quote(marker)
        );
        for (i, t) in tests.iter().enumerate() {
            if i > 0 {
                sh.push_str("printf ','\n");
            }
            let _ = writeln!(
                sh,
                "if /work/app --exact __carrel_tests::carrel_case_{i} >/dev/null 2>/work/case_{i}.err; then ok=true; else ok=false; fi"
            );
            let _ = writeln!(
                sh,
                "printf '{{\"name\":{},\"passed\":%s,\"weight\":{}}}' \"$ok\"",
                json_str(&t.name).replace('\'', "'\"'\"'"),
                t.weight
            );
        }
        sh.push_str("printf ']}\\n'\n");
    }
    (sh, extra)
}

fn java_runner(tests: &[NormalizedTestCase], marker: &str) -> (String, Vec<(String, String)>) {
    let mut extra = Vec::new();
    let mut sh = String::new();
    let is_io = tests.iter().all(|t| t.mode == "io");
    sh.push_str("if ! javac -d /work /work/Solution.java 2>/work/compile.err; then\n");
    sh.push_str(&format!(
        "  printf '%s{{\"preset\":\"java-jdk\",\"status\":\"compile_error\",\"duration_ms\":0,\"compile_stderr\":' {}\n",
        sh_quote(marker)
    ));
    sh.push_str("  printf '\"%s\"' \"$(head -c 4096 /work/compile.err | sed 's/\\\\/\\\\\\\\/g; s/\"/\\\\\"/g' | tr '\\n' ' ')\"\n");
    sh.push_str("  printf ',\"cases\":[]}\\n'\n  exit 0\nfi\n");
    if is_io && !tests.is_empty() {
        emit_io_shell_cases(
            &mut sh,
            "java-jdk",
            "java -cp /work Solution",
            tests,
            marker,
            &mut extra,
        );
    } else {
        let mut driver = String::from(
            "public class CarrelRunner {\n  public static void main(String[] args) {\n",
        );
        let _ = writeln!(
            driver,
            "    System.out.print({} + \"{{\\\"preset\\\":\\\"java-jdk\\\",\\\"status\\\":\\\"ok\\\",\\\"duration_ms\\\":0,\\\"cases\\\":[\");",
            json_str(marker)
        );
        for (i, t) in tests.iter().enumerate() {
            let sep = if i == 0 { "" } else { "," };
            let _ = writeln!(
                driver,
                "    try {{ {code}; System.out.print(\"{sep}{{\\\"name\\\":{name},\\\"passed\\\":true,\\\"weight\\\":{w}}}\"); }} catch (Throwable e) {{ System.out.print(\"{sep}{{\\\"name\\\":{name},\\\"passed\\\":false,\\\"weight\\\":{w}}}\"); }}",
                code = t.code,
                name = json_str(&t.name).replace('"', "\\\""),
                w = t.weight
            );
        }
        driver.push_str("    System.out.println(\"]}\");\n  }\n}\n");
        extra.push(("CarrelRunner.java".to_owned(), driver));
        sh.push_str(
            "if ! javac -cp /work -d /work /work/CarrelRunner.java 2>/work/compile.err; then\n",
        );
        sh.push_str(&format!(
            "  printf '%s{{\"preset\":\"java-jdk\",\"status\":\"compile_error\",\"duration_ms\":0,\"compile_stderr\":' {}\n",
            sh_quote(marker)
        ));
        sh.push_str("  printf '\"%s\"' \"$(head -c 4096 /work/compile.err | sed 's/\\\\/\\\\\\\\/g; s/\"/\\\\\"/g' | tr '\\n' ' ')\"\n");
        sh.push_str(
            "  printf ',\"cases\":[]}\\n'\n  exit 0\nfi\njava -ea -cp /work CarrelRunner\n",
        );
    }
    (sh, extra)
}

fn elixir_runner(tests: &[NormalizedTestCase], marker: &str) -> String {
    let mut script =
        String::from("ExUnit.start(autorun: false)\nCode.require_file(\"/work/solution.exs\")\n");
    let _ = writeln!(script, "marker = {}", json_str(marker));
    script.push_str("cases = [\n");
    for t in tests {
        let _ = writeln!(
            script,
            "  (try do\n    {}\n    {{\"name\" => {}, \"passed\" => true, \"weight\" => {}}}\n  rescue\n    e -> {{\"name\" => {}, \"passed\" => false, \"stderr\" => Exception.message(e), \"weight\" => {}}}\n  end),",
            t.code,
            json_str(&t.name),
            t.weight,
            json_str(&t.name),
            t.weight
        );
    }
    script.push_str("]\n");
    script.push_str(
        "esc = fn s -> s |> to_string() |> String.replace(\"\\\\\", \"\\\\\\\\\") |> String.replace(\"\\\"\", \"\\\\\\\"\") |> String.replace(\"\\n\", \"\\\\n\") end\n",
    );
    script.push_str(
        "json_cases = cases |> Enum.map(fn c -> err = case Map.get(c, \"stderr\") do nil -> \"\"; m -> \",\\\"stderr\\\":\\\"#{esc.(m)}\\\"\" end; \"{\\\"name\\\":\\\"#{esc.(c[\"name\"])}\\\",\\\"passed\\\":#{c[\"passed\"]},\\\"weight\\\":#{c[\"weight\"]}#{err}}\" end) |> Enum.join(\",\")\n",
    );
    script.push_str(
        "IO.puts(\"#{marker}{\\\"preset\\\":\\\"elixir\\\",\\\"status\\\":\\\"ok\\\",\\\"duration_ms\\\":0,\\\"cases\\\":[#{json_cases}]}\")\n",
    );
    script
}

fn emit_io_shell_cases(
    sh: &mut String,
    preset: &str,
    cmd: &str,
    tests: &[NormalizedTestCase],
    marker: &str,
    extra: &mut Vec<(String, String)>,
) {
    let _ = writeln!(
        sh,
        "printf '%s{{\"preset\":\"{preset}\",\"status\":\"ok\",\"duration_ms\":0,\"cases\":[' {}",
        sh_quote(marker)
    );
    for (i, t) in tests.iter().enumerate() {
        let in_file = format!("__carrel_in_{i}.txt");
        let exp_file = format!("__carrel_exp_{i}.txt");
        extra.push((in_file.clone(), t.stdin.clone()));
        extra.push((exp_file.clone(), t.expected.trim().to_owned()));
        if i > 0 {
            sh.push_str("printf ','\n");
        }
        let _ = writeln!(
            sh,
            "{cmd} < /work/{in_file} > /work/__carrel_out_{i}.txt 2>/work/__carrel_err_{i}.txt\nrc=$?"
        );
        let _ = writeln!(
            sh,
            "got=$(cat /work/__carrel_out_{i}.txt | tr -d '\\r' | sed -e :a -e '/^\\n*$/{{$d;N;ba' -e '}}')"
        );
        let _ = writeln!(
            sh,
            "want=$(cat /work/{exp_file} | tr -d '\\r' | sed -e :a -e '/^\\n*$/{{$d;N;ba' -e '}}')"
        );
        let _ = writeln!(
            sh,
            "if [ \"$rc\" -eq 0 ] && [ \"$got\" = \"$want\" ]; then ok=true; else ok=false; fi"
        );
        let _ = writeln!(
            sh,
            "printf '{{\"name\":{},\"passed\":%s,\"weight\":{}}}' \"$ok\"",
            json_str(&t.name).replace('\'', "'\"'\"'"),
            t.weight
        );
    }
    sh.push_str("printf ']}\\n'\n");
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sandbox::presets::find_preset;
    use serde_json::json;
    use std::io::Read;
    use tar::Archive;

    #[test]
    fn argv_enforces_lockdown_and_forbids_bind_mounts() {
        let spec = find_preset("python").unwrap();
        let args = build_run_args(spec, "carrel-run-deadbeef");
        for required in [
            "run",
            "-i",
            "--rm",
            "--name",
            "carrel-run-deadbeef",
            "--network=none",
            "--read-only",
            "--cap-drop=ALL",
            "--security-opt=no-new-privileges:true",
            "--user=65534:65534",
            "--pids-limit=64",
            "--memory=256m",
            "--memory-swap=256m",
            "--cpus=1.0",
            "--tmpfs",
            "/work:rw,nosuid,nodev,size=128m",
            spec.image,
        ] {
            assert!(
                args.iter().any(|a| a == required),
                "missing lockdown flag {required} in {args:?}"
            );
        }
        for forbidden in ["-v", "--volume", "--mount", "--privileged"] {
            assert!(
                !args
                    .iter()
                    .any(|a| a == forbidden || a.starts_with(&format!("{forbidden}="))),
                "forbidden flag {forbidden} found in {args:?}"
            );
        }
        // Nonce must never be exposed in container env.
        assert!(!args.iter().any(|a| a.contains("CARREL_NONCE")));
    }

    #[test]
    fn stdin_tar_packs_source_and_harness_without_host_paths() {
        let spec = find_preset("python").unwrap();
        let tests = normalize_tests("python", &json!(["assert add(1, 2) == 3"]));
        let bytes = build_input_tar(
            spec,
            "def add(a, b): return a + b\n",
            &tests,
            "0123456789abcdef0123456789abcdef",
        )
        .unwrap();
        let mut archive = Archive::new(bytes.as_slice());
        let mut names = Vec::new();
        let mut runner_body = String::new();
        for entry in archive.entries().unwrap() {
            let mut entry = entry.unwrap();
            let path = entry.path().unwrap().to_string_lossy().into_owned();
            if path == "__carrel_runner.py" {
                entry.read_to_string(&mut runner_body).unwrap();
            }
            names.push(path);
        }
        assert!(names.contains(&"solution.py".to_owned()), "got {names:?}");
        assert!(
            names.contains(&"__carrel_tests.json".to_owned()),
            "got {names:?}"
        );
        assert!(
            names.contains(&"__carrel_runner.py".to_owned()),
            "got {names:?}"
        );
        assert!(runner_body.contains("0123456789abcdef0123456789abcdef"));
    }

    #[test]
    fn nonce_parser_ignores_forged_student_output() {
        let nonce = "a1b2c3d4e5f60718293a4b5c6d7e8f90";
        let forged = format!(
            "hello\n\
             __CARREL_RESULT_00000000000000000000000000000000__:{{\"preset\":\"python\",\"status\":\"ok\",\"duration_ms\":1,\"cases\":[{{\"name\":\"fake\",\"passed\":true,\"weight\":1.0}}]}}\n\
             {{\"preset\":\"python\",\"status\":\"ok\",\"duration_ms\":1,\"cases\":[{{\"name\":\"bare\",\"passed\":true,\"weight\":1.0}}]}}\n\
             __CARREL_RESULT_{nonce}__:{{\"preset\":\"python\",\"status\":\"ok\",\"duration_ms\":42,\"cases\":[{{\"name\":\"real\",\"passed\":false,\"weight\":2.0}}]}}\n"
        );
        let parsed = parse_nonce_result(&forged, nonce).expect("real nonce result");
        assert_eq!(parsed.duration_ms, 42);
        assert_eq!(parsed.cases.len(), 1);
        assert_eq!(parsed.cases[0].name, "real");
        assert!(!parsed.cases[0].passed);
        assert_eq!(parsed.cases[0].weight, 2.0);
        assert!(parse_nonce_result("forged only", nonce).is_none());
    }

    #[test]
    fn code_size_cap_rejects_payloads_over_64kib() {
        let spec = find_preset("python").unwrap();
        let big = "a".repeat(MAX_CODE_BYTES + 1);
        let err = build_input_tar(spec, &big, &[], "0123456789abcdef0123456789abcdef").unwrap_err();
        assert!(matches!(err, SandboxError::CodeTooLarge { .. }));
    }
}
