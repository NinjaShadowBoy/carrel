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
        "python" | "sql" => {
            "mkdir -p /work/tmp && tar -xf - -C /work && python3 -I /work/__carrel_runner.py"
        }
        "c-gcc" | "cpp" | "rust" | "java-jdk" | "bash" => {
            "mkdir -p /work/tmp && tar -xf - -C /work && sh /work/__carrel_run.sh"
        }
        "go" => {
            "mkdir -p /work/tmp /work/.gocache /work/.gopath /work/.gomodcache && tar -xf - -C /work && sh /work/__carrel_run.sh"
        }
        "elixir" => "mkdir -p /work/tmp && tar -xf - -C /work && elixir /work/__carrel_runner.exs",
        "javascript" | "typescript" => {
            "mkdir -p /work/tmp && tar -xf - -C /work && node --max-old-space-size=192 /work/__carrel_runner.mjs"
        }
        "php" => {
            "mkdir -p /work/tmp && tar -xf - -C /work && php -d zend.assertions=1 -d assert.exception=1 /work/__carrel_runner.php"
        }
        "ruby" => {
            "mkdir -p /work/tmp /work/.gem && tar -xf - -C /work && ruby /work/__carrel_runner.rb"
        }
        "csharp" => {
            "mkdir -p /work/tmp /work/.dotnet /work/.nuget && tar -xf - -C /work && sh /work/__carrel_run.sh"
        }
        _ => "exit 2",
    };

    let mut args = vec![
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
        "TMPDIR=/work/tmp".to_owned(),
        "--env".to_owned(),
        "PATH=/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin".to_owned(),
    ];

    match spec.id {
        "java-jdk" => {
            push_env(
                &mut args,
                "JAVA_TOOL_OPTIONS=-XX:-UsePerfData -XX:+UseSerialGC -XX:MaxRAMPercentage=75.0",
            );
        }
        "javascript" | "typescript" => {
            push_env(&mut args, "NODE_OPTIONS=--max-old-space-size=192");
        }
        "go" => {
            push_env(&mut args, "GOCACHE=/work/.gocache");
            push_env(&mut args, "GOPATH=/work/.gopath");
            push_env(&mut args, "GOMODCACHE=/work/.gomodcache");
            push_env(&mut args, "GOFLAGS=-buildvcs=false");
        }
        "ruby" => {
            push_env(&mut args, "GEM_HOME=/work/.gem");
        }
        "csharp" => {
            push_env(&mut args, "DOTNET_EnableDiagnostics=0");
            push_env(&mut args, "COMPlus_EnableDiagnostics=0");
            push_env(&mut args, "DOTNET_CLI_HOME=/work/.dotnet");
            push_env(&mut args, "DOTNET_CLI_TELEMETRY_OPTOUT=1");
            push_env(&mut args, "DOTNET_SYSTEM_GLOBALIZATION_INVARIANT=1");
            push_env(&mut args, "DOTNET_NOLOGO=1");
            push_env(&mut args, "NUGET_PACKAGES=/work/.nuget");
        }
        _ => {}
    }

    args.push(spec.image.to_owned());
    args.push("/bin/sh".to_owned());
    args.push("-c".to_owned());
    args.push(bootstrap.to_owned());
    args
}

fn push_env(args: &mut Vec<String>, entry: &str) {
    args.push("--env".to_owned());
    args.push(entry.to_owned());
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
        "cpp" => {
            let (sh, extra) = cpp_runner(tests, &marker);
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
        "javascript" | "typescript" => {
            let cases_json = serde_json::to_string(tests)
                .map_err(|e| SandboxError::Internal(format!("serialize tests: {e}")))?;
            append_file(&mut builder, "__carrel_tests.json", cases_json.as_bytes())?;
            let is_ts = spec.id == "typescript";
            append_file(
                &mut builder,
                "__carrel_runner.mjs",
                node_runner(&marker, spec.id, spec.source_file, is_ts).as_bytes(),
            )?;
        }
        "go" => {
            let (sh, extra) = go_runner(code, tests, &marker);
            append_file(&mut builder, "__carrel_run.sh", sh.as_bytes())?;
            for (name, content) in extra {
                append_file(&mut builder, &name, content.as_bytes())?;
            }
        }
        "bash" => {
            let (sh, extra) = bash_runner(tests, &marker);
            append_file(&mut builder, "__carrel_run.sh", sh.as_bytes())?;
            for (name, content) in extra {
                append_file(&mut builder, &name, content.as_bytes())?;
            }
        }
        "php" => {
            let cases_json = serde_json::to_string(tests)
                .map_err(|e| SandboxError::Internal(format!("serialize tests: {e}")))?;
            append_file(&mut builder, "__carrel_tests.json", cases_json.as_bytes())?;
            append_file(
                &mut builder,
                "__carrel_runner.php",
                php_runner(&marker).as_bytes(),
            )?;
        }
        "ruby" => {
            let cases_json = serde_json::to_string(tests)
                .map_err(|e| SandboxError::Internal(format!("serialize tests: {e}")))?;
            append_file(&mut builder, "__carrel_tests.json", cases_json.as_bytes())?;
            append_file(
                &mut builder,
                "__carrel_runner.rb",
                ruby_runner(&marker).as_bytes(),
            )?;
        }
        "csharp" => {
            let (sh, extra) = csharp_runner(tests, &marker);
            append_file(&mut builder, "__carrel_run.sh", sh.as_bytes())?;
            for (name, content) in extra {
                append_file(&mut builder, &name, content.as_bytes())?;
            }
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

/// Double-encode a JSON string token for safe embedding inside a C/C++/Java
/// `printf`/string literal format string.
fn embedded_json_token(s: &str) -> String {
    json_str(s).replace('\\', "\\\\").replace('"', "\\\"")
}

fn sh_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\"'\"'"))
}

fn emit_compile_error_json(sh: &mut String, preset: &str, marker: &str) {
    let _ = writeln!(
        sh,
        "  printf '%s{{\"preset\":\"{preset}\",\"status\":\"compile_error\",\"duration_ms\":0,\"compile_stderr\":' {}",
        sh_quote(marker)
    );
    sh.push_str(
        "  printf '\"%s\"' \"$(head -c 4096 /work/compile.err | tr '\\r\\n\\t' '   ' | sed 's/\\\\/\\\\\\\\/g; s/\"/\\\\\"/g')\"\n",
    );
    sh.push_str("  printf ',\"cases\":[]}\\n'\n  exit 0\n");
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
        emit_compile_error_json(&mut sh, "c-gcc", marker);
        sh.push_str("fi\n");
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
                embedded_json_token(&t.name),
                t.weight
            );
        }
        driver.push_str("  printf(\"]}}\\n\");\n  return 0;\n}\n");
        extra.push(("__carrel_driver.c".to_owned(), driver));
        sh.push_str(
            "if ! gcc -std=c11 -Wall -Wextra -O1 -fsanitize=undefined /work/solution.c /work/__carrel_driver.c -o /work/app 2>/work/compile.err; then\n",
        );
        emit_compile_error_json(&mut sh, "c-gcc", marker);
        sh.push_str("fi\n/work/app\n");
    }
    (sh, extra)
}

fn cpp_runner(tests: &[NormalizedTestCase], marker: &str) -> (String, Vec<(String, String)>) {
    let mut extra = Vec::new();
    let is_io = tests.iter().all(|t| t.mode == "io");
    let mut sh = String::new();
    if is_io && !tests.is_empty() {
        sh.push_str(
            "if ! g++ -std=c++20 -Wall -Wextra -O1 -fsanitize=undefined /work/solution.cpp -o /work/app 2>/work/compile.err; then\n",
        );
        emit_compile_error_json(&mut sh, "cpp", marker);
        sh.push_str("fi\n");
        emit_io_shell_cases(&mut sh, "cpp", "/work/app", tests, marker, &mut extra);
    } else {
        let mut driver = String::from(
            "#include <cassert>\n#include <cmath>\n#include <cstdint>\n#include <cstdio>\n#include <cstdlib>\n#include <exception>\n#include <iostream>\n#include <string>\n#include <vector>\n#include \"/work/solution.cpp\"\n",
        );
        for (i, t) in tests.iter().enumerate() {
            let _ = writeln!(
                driver,
                "static int carrel_test_{i}() {{\n{}\n  return 1;\n}}",
                t.code
            );
        }
        driver.push_str("int main() {\n");
        let _ = writeln!(
            driver,
            "  std::printf(\"%s{{\\\"preset\\\":\\\"cpp\\\",\\\"status\\\":\\\"ok\\\",\\\"duration_ms\\\":0,\\\"cases\\\":[\", {});",
            json_str(marker)
        );
        for (i, t) in tests.iter().enumerate() {
            let sep = if i == 0 { "" } else { "," };
            let _ = writeln!(
                driver,
                "  {{ int ok = 0; try {{ ok = carrel_test_{i}(); }} catch (...) {{ ok = 0; }} std::printf(\"{sep}{{\\\"name\\\":{},\\\"passed\\\":%s,\\\"weight\\\":{}}}\", ok ? \"true\" : \"false\"); }}",
                embedded_json_token(&t.name),
                t.weight
            );
        }
        driver.push_str("  std::printf(\"]}}\\n\");\n  return 0;\n}\n");
        extra.push(("__carrel_driver.cpp".to_owned(), driver));
        sh.push_str(
            "if ! g++ -std=c++20 -Wall -Wextra -O1 -fsanitize=undefined /work/__carrel_driver.cpp -o /work/app 2>/work/compile.err; then\n",
        );
        emit_compile_error_json(&mut sh, "cpp", marker);
        sh.push_str("fi\n/work/app\n");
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
        emit_compile_error_json(&mut sh, "rust", marker);
        sh.push_str("fi\n");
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
        emit_compile_error_json(&mut sh, "rust", marker);
        sh.push_str("fi\n");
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
    emit_compile_error_json(&mut sh, "java-jdk", marker);
    sh.push_str("fi\n");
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
                name = embedded_json_token(&t.name),
                w = t.weight
            );
        }
        driver.push_str("    System.out.println(\"]}\");\n  }\n}\n");
        extra.push(("CarrelRunner.java".to_owned(), driver));
        sh.push_str(
            "if ! javac -cp /work -d /work /work/CarrelRunner.java 2>/work/compile.err; then\n",
        );
        emit_compile_error_json(&mut sh, "java-jdk", marker);
        sh.push_str("fi\njava -ea -cp /work CarrelRunner\n");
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

fn node_runner(marker: &str, preset: &str, source_file: &str, is_ts: bool) -> String {
    format!(
        r#"import fs from 'node:fs';
import {{ spawnSync }} from 'node:child_process';

const MARKER = {marker};
const PRESET = {preset};
const SRC_PATH = '/work/' + {source_file};
const IS_TS = {is_ts};
const MAX_OUT = {max_out};
const t0 = Date.now();
const [maj, min] = process.versions.node.split('.').map(Number);
const tsFlags = IS_TS && (maj === 22 && min < 18) ? ['--experimental-strip-types'] : [];
const memFlags = ['--max-old-space-size=192'];

const tests = JSON.parse(fs.readFileSync('/work/__carrel_tests.json', 'utf8'));
const src = fs.readFileSync(SRC_PATH, 'utf8');

if (!IS_TS) {{
  const chk = spawnSync(process.execPath, ['--check', SRC_PATH], {{ encoding: 'utf8', timeout: 5000 }});
  if (chk.status !== 0) {{
    const err = (chk.stderr || chk.stdout || 'SyntaxError').slice(0, MAX_OUT);
    console.log(MARKER + JSON.stringify({{ preset: PRESET, status: 'compile_error', duration_ms: Date.now() - t0, compile_stderr: err, cases: [] }}));
    process.exit(0);
  }}
}}

const cases = [];
for (let i = 0; i < tests.length; i++) {{
  const t = tests[i];
  const name = t.name || `case_${{i + 1}}`;
  const weight = Number(t.weight) > 0 ? Number(t.weight) : 1.0;
  if (t.mode === 'io') {{
    const p = spawnSync(process.execPath, [...memFlags, ...tsFlags, SRC_PATH], {{
      input: t.stdin || '',
      encoding: 'utf8',
      timeout: 5000,
      maxBuffer: MAX_OUT * 4,
    }});
    const actual = (p.stdout || '').replace(/\r\n/g, '\n').trim();
    const expected = (t.expected || '').replace(/\r\n/g, '\n').trim();
    const passed = p.status === 0 && !p.error && actual === expected;
    const errText = p.error ? String(p.error) : (p.stderr || '');
    cases.push({{
      name,
      passed,
      expected: expected.slice(0, MAX_OUT),
      actual: actual.slice(0, MAX_OUT),
      stderr: errText ? errText.slice(0, MAX_OUT) : undefined,
      weight,
    }});
  }} else {{
    const ext = IS_TS ? 'ts' : 'js';
    const casePath = `/work/__carrel_case_${{i}}.${{ext}}`;
    const body = IS_TS
      ? `import assert from 'node:assert/strict';\n${{src}}\n;\n${{t.code || ''}}\n`
      : `'use strict';\nconst assert = require('node:assert/strict');\n${{src}}\n;\n${{t.code || ''}}\n`;
    fs.writeFileSync(casePath, body, 'utf8');
    const p = spawnSync(process.execPath, [...memFlags, ...tsFlags, casePath], {{
      encoding: 'utf8',
      timeout: 5000,
      maxBuffer: MAX_OUT * 4,
    }});
    const passed = p.status === 0 && !p.error;
    const errText = p.error ? String(p.error) : (p.stderr || '');
    cases.push({{
      name,
      passed,
      stderr: !passed && errText ? errText.slice(-MAX_OUT) : undefined,
      weight,
    }});
  }}
}}

console.log(MARKER + JSON.stringify({{ preset: PRESET, status: 'ok', duration_ms: Date.now() - t0, cases }}));
"#,
        marker = json_str(marker),
        preset = json_str(preset),
        source_file = json_str(source_file),
        is_ts = if is_ts { "true" } else { "false" },
        max_out = MAX_OUTPUT_BYTES,
    )
}

fn detect_go_package(code: &str) -> &str {
    for line in code.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("package ") {
            let pkg = rest
                .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
                .next()
                .unwrap_or("");
            if !pkg.is_empty() {
                return pkg;
            }
        }
    }
    "main"
}

fn go_runner(
    code: &str,
    tests: &[NormalizedTestCase],
    marker: &str,
) -> (String, Vec<(String, String)>) {
    let mut extra = vec![(
        "go.mod".to_owned(),
        "module carrel_solution\n\ngo 1.24\n".to_owned(),
    )];
    let mut sh = String::new();
    let is_io = tests.iter().all(|t| t.mode == "io");
    if is_io && !tests.is_empty() {
        sh.push_str("if ! go build -o /work/app /work/solution.go 2>/work/compile.err; then\n");
        emit_compile_error_json(&mut sh, "go", marker);
        sh.push_str("fi\n");
        emit_io_shell_cases(&mut sh, "go", "/work/app", tests, marker, &mut extra);
    } else {
        let pkg = detect_go_package(code);
        let mut test_src = format!("package {pkg}\n\nimport \"testing\"\n\n");
        for (i, t) in tests.iter().enumerate() {
            let _ = writeln!(
                test_src,
                "func TestCarrelCase{i}(t *testing.T) {{\n{}\n}}\n",
                t.code
            );
        }
        extra.push(("solution_test.go".to_owned(), test_src));
        sh.push_str("if ! go test -c -o /work/app.test . 2>/work/compile.err; then\n");
        emit_compile_error_json(&mut sh, "go", marker);
        sh.push_str("fi\n");
        let _ = writeln!(
            sh,
            "printf '%s{{\"preset\":\"go\",\"status\":\"ok\",\"duration_ms\":0,\"cases\":[' {}",
            sh_quote(marker)
        );
        for (i, t) in tests.iter().enumerate() {
            if i > 0 {
                sh.push_str("printf ','\n");
            }
            let _ = writeln!(
                sh,
                "if /work/app.test -test.run '^TestCarrelCase{i}$' >/dev/null 2>/work/case_{i}.err; then ok=true; else ok=false; fi"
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

fn bash_runner(tests: &[NormalizedTestCase], marker: &str) -> (String, Vec<(String, String)>) {
    let mut extra = Vec::new();
    let mut sh = String::new();
    sh.push_str("if ! bash -n /work/solution.sh 2>/work/compile.err; then\n");
    emit_compile_error_json(&mut sh, "bash", marker);
    sh.push_str("fi\n");
    let is_io = tests.iter().all(|t| t.mode == "io");
    if is_io && !tests.is_empty() {
        emit_io_shell_cases(
            &mut sh,
            "bash",
            "bash /work/solution.sh",
            tests,
            marker,
            &mut extra,
        );
    } else {
        let _ = writeln!(
            sh,
            "printf '%s{{\"preset\":\"bash\",\"status\":\"ok\",\"duration_ms\":0,\"cases\":[' {}",
            sh_quote(marker)
        );
        for (i, t) in tests.iter().enumerate() {
            let case_file = format!("__carrel_case_{i}.sh");
            let script = format!("set -e\nsource /work/solution.sh\n{}\n", t.code);
            extra.push((case_file.clone(), script));
            if i > 0 {
                sh.push_str("printf ','\n");
            }
            let _ = writeln!(
                sh,
                "if bash /work/{case_file} >/dev/null 2>/work/case_{i}.err; then ok=true; else ok=false; fi"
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

fn php_runner(marker: &str) -> String {
    format!(
        r#"<?php
$MARKER = {marker};
$MAX_OUT = {max_out};
$t0 = microtime(true);
$phpFlags = ['php', '-d', 'zend.assertions=1', '-d', 'assert.exception=1'];

$lintDesc = [1 => ['pipe', 'w'], 2 => ['pipe', 'w']];
$lintProc = proc_open(['php', '-l', '/work/solution.php'], $lintDesc, $lintPipes);
$lintOut = stream_get_contents($lintPipes[1]);
$lintErr = stream_get_contents($lintPipes[2]);
fclose($lintPipes[1]);
fclose($lintPipes[2]);
if (proc_close($lintProc) !== 0) {{
    $err = substr(trim($lintErr !== '' ? $lintErr : $lintOut), 0, $MAX_OUT);
    echo $MARKER . json_encode([
        'preset' => 'php',
        'status' => 'compile_error',
        'duration_ms' => (int)((microtime(true) - $t0) * 1000),
        'compile_stderr' => $err,
        'cases' => [],
    ]) . "\n";
    exit(0);
}}

$tests = json_decode(file_get_contents('/work/__carrel_tests.json'), true) ?: [];
$cases = [];
foreach ($tests as $i => $t) {{
    $name = isset($t['name']) && $t['name'] !== '' ? $t['name'] : 'case_' . ($i + 1);
    $weight = isset($t['weight']) && (float)$t['weight'] > 0 ? (float)$t['weight'] : 1.0;
    $mode = $t['mode'] ?? 'unit';
    if ($mode === 'io') {{
        $desc = [0 => ['pipe', 'r'], 1 => ['pipe', 'w'], 2 => ['pipe', 'w']];
        $proc = proc_open(array_merge($phpFlags, ['/work/solution.php']), $desc, $pipes);
        fwrite($pipes[0], $t['stdin'] ?? '');
        fclose($pipes[0]);
        $out = stream_get_contents($pipes[1]);
        $err = stream_get_contents($pipes[2]);
        fclose($pipes[1]);
        fclose($pipes[2]);
        $rc = proc_close($proc);
        $actual = trim(str_replace("\r\n", "\n", $out));
        $expected = trim(str_replace("\r\n", "\n", $t['expected'] ?? ''));
        $entry = [
            'name' => $name,
            'passed' => ($rc === 0 && $actual === $expected),
            'expected' => substr($expected, 0, $MAX_OUT),
            'actual' => substr($actual, 0, $MAX_OUT),
            'weight' => $weight,
        ];
        if (trim($err) !== '') {{
            $entry['stderr'] = substr($err, 0, $MAX_OUT);
        }}
        $cases[] = $entry;
    }} else {{
        $caseFile = "/work/__carrel_case_{{$i}}.php";
        $caseCode = "<?php\nrequire '/work/solution.php';\n" . ($t['code'] ?? '') . "\n";
        file_put_contents($caseFile, $caseCode);
        $desc = [1 => ['pipe', 'w'], 2 => ['pipe', 'w']];
        $proc = proc_open(array_merge($phpFlags, [$caseFile]), $desc, $pipes);
        stream_get_contents($pipes[1]);
        $err = stream_get_contents($pipes[2]);
        fclose($pipes[1]);
        fclose($pipes[2]);
        $rc = proc_close($proc);
        $entry = [
            'name' => $name,
            'passed' => ($rc === 0),
            'weight' => $weight,
        ];
        if ($rc !== 0 && trim($err) !== '') {{
            $entry['stderr'] = substr($err, -$MAX_OUT);
        }}
        $cases[] = $entry;
    }}
}}

echo $MARKER . json_encode([
    'preset' => 'php',
    'status' => 'ok',
    'duration_ms' => (int)((microtime(true) - $t0) * 1000),
    'cases' => $cases,
]) . "\n";
"#,
        marker = json_str(marker),
        max_out = MAX_OUTPUT_BYTES,
    )
}

fn ruby_runner(marker: &str) -> String {
    format!(
        r#"require 'json'
require 'open3'

MARKER = {marker}
MAX_OUT = {max_out}
t0 = Process.clock_gettime(Process::CLOCK_MONOTONIC)

_, chk_err, chk_status = Open3.capture3('ruby', '-c', '/work/solution.rb')
unless chk_status.success?
  puts(MARKER + JSON.generate({{
    preset: 'ruby',
    status: 'compile_error',
    duration_ms: ((Process.clock_gettime(Process::CLOCK_MONOTONIC) - t0) * 1000).to_i,
    compile_stderr: chk_err[0, MAX_OUT],
    cases: []
  }}))
  exit 0
end

tests = JSON.parse(File.read('/work/__carrel_tests.json'))
cases = []
tests.each_with_index do |t, i|
  name = t['name'].to_s.empty? ? "case_#{{i + 1}}" : t['name']
  weight = t['weight'].to_f > 0 ? t['weight'].to_f : 1.0
  if t['mode'] == 'io'
    out, err, status = Open3.capture3('ruby', '/work/solution.rb', stdin_data: t['stdin'].to_s)
    actual = out.gsub("\r\n", "\n").strip
    expected = t['expected'].to_s.gsub("\r\n", "\n").strip
    entry = {{
      name: name,
      passed: status.success? && actual == expected,
      expected: expected[0, MAX_OUT],
      actual: actual[0, MAX_OUT],
      weight: weight
    }}
    entry[:stderr] = err[0, MAX_OUT] unless err.strip.empty?
    cases << entry
  else
    case_file = "/work/__carrel_case_#{{i}}.rb"
    File.write(case_file, "require_relative 'solution'\n#{{t['code']}}\n")
    _, err, status = Open3.capture3('ruby', case_file)
    entry = {{
      name: name,
      passed: status.success?,
      weight: weight
    }}
    entry[:stderr] = err[-MAX_OUT, MAX_OUT] || err if !status.success? && !err.strip.empty?
    cases << entry
  end
end

puts(MARKER + JSON.generate({{
  preset: 'ruby',
  status: 'ok',
  duration_ms: ((Process.clock_gettime(Process::CLOCK_MONOTONIC) - t0) * 1000).to_i,
  cases: cases
}}))
"#,
        marker = json_str(marker),
        max_out = MAX_OUTPUT_BYTES,
    )
}

fn csharp_runner(tests: &[NormalizedTestCase], marker: &str) -> (String, Vec<(String, String)>) {
    let is_io = tests.iter().all(|t| t.mode == "io");
    let mut extra = vec![(
        "NuGet.Config".to_owned(),
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<configuration><packageSources><clear /></packageSources></configuration>\n".to_owned(),
    )];
    let compile_items = if is_io && !tests.is_empty() {
        "    <Compile Include=\"Program.cs\" />\n".to_owned()
    } else {
        "    <Compile Include=\"Program.cs\" />\n    <Compile Include=\"CarrelRunner.cs\" />\n"
            .to_owned()
    };
    let csproj = format!(
        "<Project Sdk=\"Microsoft.NET.Sdk\">\n  <PropertyGroup>\n    <OutputType>Exe</OutputType>\n    <TargetFramework>net10.0</TargetFramework>\n    <ImplicitUsings>enable</ImplicitUsings>\n    <Nullable>enable</Nullable>\n    <EnableDefaultCompileItems>false</EnableDefaultCompileItems>\n  </PropertyGroup>\n  <ItemGroup>\n{compile_items}  </ItemGroup>\n</Project>\n"
    );
    extra.push(("CarrelApp.csproj".to_owned(), csproj));

    let mut sh = String::new();
    sh.push_str(
        "if ! dotnet build --nologo --configfile /work/NuGet.Config -c Release -o /work/out /work/CarrelApp.csproj >/dev/null 2>/work/compile.err; then\n",
    );
    emit_compile_error_json(&mut sh, "csharp", marker);
    sh.push_str("fi\n");

    if is_io && !tests.is_empty() {
        emit_io_shell_cases(
            &mut sh,
            "csharp",
            "/work/out/CarrelApp",
            tests,
            marker,
            &mut extra,
        );
    } else {
        let mut driver = String::from(
            "using System;\nusing System.Collections.Generic;\nusing System.Text.Json;\n\npublic static class CarrelRunner {\n  public static void Main() {\n    var cases = new List<object>();\n",
        );
        for t in tests {
            let _ = writeln!(
                driver,
                "    try {{\n      {}\n      cases.Add(new {{ name = {}, passed = true, weight = {} }});\n    }} catch (Exception e) {{\n      cases.Add(new {{ name = {}, passed = false, stderr = e.Message, weight = {} }});\n    }}",
                t.code,
                json_str(&t.name),
                t.weight,
                json_str(&t.name),
                t.weight
            );
        }
        let _ = writeln!(
            driver,
            "    var payload = new {{ preset = \"csharp\", status = \"ok\", duration_ms = 0, cases }};\n    Console.WriteLine({} + JsonSerializer.Serialize(payload));\n  }}\n}}",
            json_str(marker)
        );
        extra.push(("CarrelRunner.cs".to_owned(), driver));
        sh.push_str("/work/out/CarrelApp\n");
    }
    (sh, extra)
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
    use crate::sandbox::presets::{PRESETS, find_preset};
    use serde_json::json;
    use std::io::Read;
    use tar::Archive;

    fn unpack_tar(bytes: &[u8]) -> Vec<(String, String)> {
        let mut archive = Archive::new(bytes);
        let mut entries = Vec::new();
        for entry in archive.entries().unwrap() {
            let mut entry = entry.unwrap();
            let path = entry.path().unwrap().to_string_lossy().into_owned();
            let mut body = String::new();
            let _ = entry.read_to_string(&mut body);
            entries.push((path, body));
        }
        entries
    }

    #[test]
    fn argv_enforces_lockdown_tmpdir_and_forbids_bind_mounts() {
        for spec in PRESETS {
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
                "--cpus=1.0",
                "--tmpfs",
                "/work:rw,nosuid,nodev,size=128m",
                "HOME=/work",
                "TMPDIR=/work/tmp",
                spec.image,
            ] {
                assert!(
                    args.iter().any(|a| a == required),
                    "preset {} missing lockdown flag {required} in {args:?}",
                    spec.id
                );
            }
            assert!(
                args.iter()
                    .any(|a| a == &format!("--pids-limit={}", spec.pids_limit)),
                "preset {} missing pids-limit",
                spec.id
            );
            assert!(
                args.iter()
                    .any(|a| a == &format!("--memory={}", spec.memory)),
                "preset {} missing memory",
                spec.id
            );
            for forbidden in ["-v", "--volume", "--mount", "--privileged"] {
                assert!(
                    !args
                        .iter()
                        .any(|a| a == forbidden || a.starts_with(&format!("{forbidden}="))),
                    "forbidden flag {forbidden} found for preset {} in {args:?}",
                    spec.id
                );
            }
            assert!(
                args.last().unwrap().contains("mkdir -p /work/tmp"),
                "preset {} bootstrap should create /work/tmp",
                spec.id
            );
            assert!(!args.iter().any(|a| a.contains("CARREL_NONCE")));
        }
    }

    #[test]
    fn language_specific_hardening_env_flags_are_set() {
        let java_args = build_run_args(find_preset("java-jdk").unwrap(), "c-java");
        assert!(java_args.iter().any(|a| {
            a == "JAVA_TOOL_OPTIONS=-XX:-UsePerfData -XX:+UseSerialGC -XX:MaxRAMPercentage=75.0"
        }));

        let go_args = build_run_args(find_preset("go").unwrap(), "c-go");
        for flag in [
            "GOCACHE=/work/.gocache",
            "GOPATH=/work/.gopath",
            "GOMODCACHE=/work/.gomodcache",
            "GOFLAGS=-buildvcs=false",
        ] {
            assert!(go_args.iter().any(|a| a == flag), "missing {flag}");
        }

        let js_args = build_run_args(find_preset("javascript").unwrap(), "c-js");
        assert!(
            js_args
                .iter()
                .any(|a| a == "NODE_OPTIONS=--max-old-space-size=192")
        );

        let rb_args = build_run_args(find_preset("ruby").unwrap(), "c-rb");
        assert!(rb_args.iter().any(|a| a == "GEM_HOME=/work/.gem"));

        let cs_args = build_run_args(find_preset("csharp").unwrap(), "c-cs");
        for flag in [
            "DOTNET_EnableDiagnostics=0",
            "COMPlus_EnableDiagnostics=0",
            "DOTNET_CLI_HOME=/work/.dotnet",
            "DOTNET_CLI_TELEMETRY_OPTOUT=1",
            "DOTNET_SYSTEM_GLOBALIZATION_INVARIANT=1",
            "DOTNET_NOLOGO=1",
            "NUGET_PACKAGES=/work/.nuget",
            "--pids-limit=512",
            "--memory=768m",
        ] {
            assert!(cs_args.iter().any(|a| a == flag), "missing {flag}");
        }
    }

    #[test]
    fn every_preset_packs_nonce_verified_unit_and_io_harnesses() {
        let nonce = "0123456789abcdef0123456789abcdef";
        for spec in PRESETS {
            if spec.id == "sql" {
                continue;
            }
            let unit_tests = normalize_tests(spec.id, &json!([{"name": "u1", "code": "/* t */"}]));
            let unit_bytes = build_input_tar(spec, "// solution\n", &unit_tests, nonce).unwrap();
            let unit_entries = unpack_tar(&unit_bytes);
            assert!(
                unit_entries.iter().any(|(p, _)| p == spec.source_file),
                "preset {} missing source file in unit tar",
                spec.id
            );
            assert!(
                unit_entries.iter().any(|(_, b)| b.contains(nonce)),
                "preset {} missing nonce in unit harness",
                spec.id
            );

            // Elixir runner is unit-only; all other presets support io mode.
            if spec.id == "elixir" {
                continue;
            }
            let io_tests = normalize_tests(
                spec.id,
                &json!([{"name": "io1", "mode": "io", "stdin": "2\n", "expected": "4"}]),
            );
            let io_bytes = build_input_tar(spec, "// solution\n", &io_tests, nonce).unwrap();
            let io_entries = unpack_tar(&io_bytes);
            assert!(
                io_entries.iter().any(|(p, _)| p == spec.source_file),
                "preset {} missing source file in io tar",
                spec.id
            );
            assert!(
                io_entries.iter().any(|(_, b)| b.contains(nonce)),
                "preset {} missing nonce in io harness",
                spec.id
            );
        }
    }

    #[test]
    fn new_preset_harnesses_include_required_compiler_flags() {
        let nonce = "0123456789abcdef0123456789abcdef";

        let cpp_tar = build_input_tar(
            find_preset("cpp").unwrap(),
            "int add(int a, int b) { return a + b; }",
            &normalize_tests("cpp", &json!(["return add(1, 2) == 3;"])),
            nonce,
        )
        .unwrap();
        let cpp_entries = unpack_tar(&cpp_tar);
        let cpp_sh = &cpp_entries
            .iter()
            .find(|(p, _)| p == "__carrel_run.sh")
            .unwrap()
            .1;
        assert!(cpp_sh.contains("g++ -std=c++20 -Wall -Wextra -O1 -fsanitize=undefined"));

        let php_tar = build_input_tar(
            find_preset("php").unwrap(),
            "<?php function add($a, $b) { return $a + $b; }",
            &normalize_tests("php", &json!(["assert(add(1, 2) === 3);"])),
            nonce,
        )
        .unwrap();
        let php_entries = unpack_tar(&php_tar);
        let php_runner = &php_entries
            .iter()
            .find(|(p, _)| p == "__carrel_runner.php")
            .unwrap()
            .1;
        assert!(php_runner.contains("zend.assertions=1"));
        assert!(php_runner.contains("assert.exception=1"));

        let go_tar = build_input_tar(
            find_preset("go").unwrap(),
            "package demo\nfunc Add(a, b int) int { return a + b }\n",
            &normalize_tests("go", &json!(["if Add(1,2)!=3 { t.Fatal() }"])),
            nonce,
        )
        .unwrap();
        let go_entries = unpack_tar(&go_tar);
        assert!(go_entries.iter().any(|(p, _)| p == "go.mod"));
        let go_test = &go_entries
            .iter()
            .find(|(p, _)| p == "solution_test.go")
            .unwrap()
            .1;
        assert!(go_test.starts_with("package demo"));

        let cs_tar = build_input_tar(
            find_preset("csharp").unwrap(),
            "public static class S { public static int Add(int a, int b) => a + b; }",
            &normalize_tests(
                "csharp",
                &json!(["if (S.Add(1, 2) != 3) throw new Exception();"]),
            ),
            nonce,
        )
        .unwrap();
        let cs_entries = unpack_tar(&cs_tar);
        assert!(cs_entries.iter().any(|(p, _)| p == "NuGet.Config"));
        assert!(cs_entries.iter().any(|(p, _)| p == "CarrelApp.csproj"));
        assert!(cs_entries.iter().any(|(p, _)| p == "CarrelRunner.cs"));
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
        let entries = unpack_tar(&bytes);
        let names: Vec<&str> = entries.iter().map(|(p, _)| p.as_str()).collect();
        let runner_body = &entries
            .iter()
            .find(|(p, _)| p == "__carrel_runner.py")
            .unwrap()
            .1;
        assert!(names.contains(&"solution.py"), "got {names:?}");
        assert!(names.contains(&"__carrel_tests.json"), "got {names:?}");
        assert!(names.contains(&"__carrel_runner.py"), "got {names:?}");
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
