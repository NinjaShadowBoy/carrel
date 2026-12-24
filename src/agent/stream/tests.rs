use super::{Parser, extract_json, parser};

#[test]
fn qwen_result_errors_array_surfaces_real_message() {
    let mut p = parser("qwen");
    p.line(r#"{"type":"result","subtype":"error_during_execution","is_error":true,"errors":["Model 'qmodel_latest' is disabled."]}"#);
    let result = Parser::finish(p);
    assert_eq!(
        result.error.as_deref(),
        Some("Model 'qmodel_latest' is disabled.")
    );
}

#[test]
fn grok_json_object_yields_text_and_session() {
    let mut p = parser("grok");
    p.line(r#"{"text":"The answer","stopReason":"EndTurn","sessionId":"g-1"}"#);
    let result = Parser::finish(p);
    assert_eq!(result.text, "The answer");
    assert_eq!(result.session, "g-1");
    assert!(result.error.is_none());
}

#[test]
fn qwen_message_array_keeps_final_result_session_and_usage() {
    let mut p = parser("qwen");
    p.line(r#"[
            {"type":"system","subtype":"session_start","session_id":"q-1","model":"qwen3-coder-plus"},
            {"type":"assistant","session_id":"q-1","message":{"model":"qwen3-coder-plus","content":[{"type":"thinking","thinking":"hmm"},{"type":"text","text":"draft"}]}},
            {"type":"result","session_id":"q-1","is_error":false,"result":"final answer","usage":{"input_tokens":20,"output_tokens":7}}
        ]"#);
    let result = Parser::finish(p);
    assert_eq!(result.text, "final answer");
    assert_eq!(result.session, "q-1");
    assert_eq!(result.model, "qwen3-coder-plus");
    let usage = result.usage.unwrap();
    assert_eq!(usage.input_tokens, 20);
    assert_eq!(usage.output_tokens, 7);
}

#[test]
fn qwen_error_result_is_reported() {
    let mut p = parser("qwen");
    p.line(r#"{"type":"result","is_error":true,"result":"boom"}"#);
    let result = Parser::finish(p);
    assert_eq!(result.error.as_deref(), Some("boom"));
}

#[test]
fn plain_text_agent_output_is_trimmed_and_structured() {
    let mut p = parser("aider");
    p.line("\u{1b}[32mApplied edit\u{1b}[0m to src/main.rs");
    p.line(r#"{"answer":"ok"}"#);
    let result = Parser::finish(p);
    assert!(result.text.contains("Applied edit to src/main.rs"));
    assert!(!result.text.contains('\x1b'));
    assert_eq!(result.structured, Some(serde_json::json!({"answer": "ok"})));

    let empty = Parser::finish(parser("crush"));
    assert!(empty.error.is_some());
}

#[test]
fn opencode_events_yield_text_session_usage_and_errors() {
    let mut p = parser("opencode");
    p.line(r#"{"type":"step_start","sessionID":"s-1"}"#);
    p.line(r#"{"type":"text","part":{"text":"Bonjour"},"model":"m-1"}"#);
    p.line(r#"{"type":"step_finish","part":{"reason":"stop","tokens":{"input":12,"output":3},"cost":0.01}}"#);
    let result = Parser::finish(p);
    assert_eq!(result.text, "Bonjour");
    assert_eq!(result.session, "s-1");
    assert_eq!(result.model, "m-1");
    assert_eq!(result.usage.unwrap().input_tokens, 12);
    assert!(result.error.is_none());

    // Nested error.data.message (OpenCode format) and ANSI stripping.
    let mut err_p = parser("opencode");
    err_p.line(r#"{"type":"error","error":{"name":"AuthError","data":{"message":"\u001b[91mYou need to sign in to use this model.\u001b[0m"}}}"#);
    let err = Parser::finish(err_p).error.unwrap();
    assert!(
        err.contains("You need to sign in to use this model."),
        "{err}"
    );
    assert!(!err.contains('\x1b'), "ANSI codes must be stripped: {err}");
}

#[test]
fn codex_stream_extracts_message_thread_id_usage_and_turn_failed() {
    let mut p = parser("codex");
    p.line(r#"{"type":"thread.started","thread_id":"thr-1"}"#);
    p.line(r#"{"type":"item.completed","item":{"id":"i1","type":"agent_message","text":"ready"}}"#);
    p.line(r#"{"type":"turn.completed","usage":{"input_tokens":100,"cached_input_tokens":20,"output_tokens":5}}"#);
    let result = Parser::finish(p);
    assert_eq!(result.text, "ready");
    assert_eq!(result.session, "thr-1");
    let usage = result.usage.unwrap();
    assert_eq!(usage.input_tokens, 80);
    assert_eq!(usage.cache_read_tokens, Some(20));
    assert!(result.error.is_none());

    let mut fail_p = parser("codex");
    fail_p.line(r#"{"type":"turn.failed","error":{"message":"usage limit reached"}}"#);
    assert!(
        Parser::finish(fail_p)
            .error
            .unwrap()
            .contains("usage limit reached")
    );

    let mut cmd_p = parser("codex");
    cmd_p.line(r#"{"type":"item.completed","item":{"id":"c1","type":"command_execution","status":"failed","exit_code":1,"aggregated_output":"boom"}}"#);
    let logs = cmd_p.take_logs();
    assert!(
        logs.iter()
            .any(|l| l.kind == "error" && l.text.contains("Command failed: boom")),
        "expected error log for positive non-zero exit_code, got {logs:?}"
    );
}

#[test]
fn claude_structured_and_errors_are_captured() {
    let mut p = parser("claude");
    p.line(r#"{"type":"result","subtype":"success","result":"{\"ok\":true}","is_error":false}"#);
    let result = Parser::finish(p);
    assert_eq!(result.structured.unwrap()["ok"], true);
    assert!(result.error.is_none());

    let mut err_p = parser("claude");
    err_p.line(r#"{"type":"result","subtype":"error_max_turns","is_error":true,"result":""}"#);
    assert!(
        Parser::finish(err_p)
            .error
            .unwrap()
            .contains("error_max_turns")
    );
}

#[test]
fn extract_json_handles_raw_fenced_and_inline() {
    assert_eq!(extract_json(r#"{"a":1}"#).unwrap()["a"], 1);
    assert_eq!(extract_json("```json\n{\"a\":2}\n```").unwrap()["a"], 2);
    assert_eq!(
        extract_json("Result: {\"a\":{\"b\":3}} ok").unwrap()["a"]["b"],
        3
    );
    assert!(extract_json("no json here").is_none());
}

#[test]
fn claude_partial_stream_dedups_and_pairs_tool_results() {
    use super::{ActivityDetail, MAX_PREVIEW_BYTES};
    let mut p = parser("claude");
    p.line(r#"{"type":"stream_event","event":{"type":"message_start","message":{"usage":{"input_tokens":10,"cache_read_input_tokens":4}}}}"#);
    p.line(r#"{"type":"stream_event","event":{"type":"content_block_start","index":0,"content_block":{"type":"thinking"}}}"#);
    p.line(r#"{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"thinking_delta","thinking":"Plan "}}}"#);
    p.line(r#"{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"thinking_delta","thinking":"next"}}}"#);
    p.line(r#"{"type":"stream_event","event":{"type":"content_block_stop","index":0}}"#);
    p.line(r#"{"type":"stream_event","event":{"type":"content_block_start","index":1,"content_block":{"type":"text"}}}"#);
    p.line(r#"{"type":"stream_event","event":{"type":"content_block_delta","index":1,"delta":{"type":"text_delta","text":"Hello "}}}"#);
    p.line(r#"{"type":"stream_event","event":{"type":"content_block_delta","index":1,"delta":{"type":"text_delta","text":"world"}}}"#);
    p.line(
        r#"{"type":"stream_event","event":{"type":"message_delta","usage":{"output_tokens":7}}}"#,
    );
    let live_usage = p
        .take_usage()
        .expect("expected live usage from stream_event");
    assert_eq!(live_usage.input_tokens, 10);
    assert_eq!(live_usage.output_tokens, 7);
    assert_eq!(live_usage.cache_read_tokens, Some(4));

    // Final assistant message repeats thinking + text; dedup must skip duplicates.
    p.line(r#"{"type":"assistant","parent_tool_use_id":"parent-1","message":{"content":[{"type":"thinking","thinking":"Plan next"},{"type":"text","text":"Hello world"},{"type":"tool_use","id":"tu-1","name":"Write","input":{"file_path":"/c/study/lessons/01/lesson.md"}},{"type":"tool_use","id":"tu-2","name":"TodoWrite","input":{"todos":[{"content":"Write intro","status":"completed"},{"content":"Add diagram","status":"in_progress"}]}}]}}"#);
    let big = "x".repeat(4000);
    p.line(&format!(
            r#"{{"type":"user","message":{{"content":[{{"type":"tool_result","tool_use_id":"tu-1","is_error":false,"content":"{big}"}},{{"type":"tool_result","tool_use_id":"tu-2","is_error":true,"content":"todo failed"}}]}}}}"#
        ));
    let logs = p.take_logs();

    let text_deltas: Vec<&str> = logs
        .iter()
        .filter(|l| matches!(l.detail, Some(ActivityDetail::Text { delta: true })))
        .map(|l| l.text.as_str())
        .collect();
    assert_eq!(text_deltas, vec!["Hello ", "world"]);
    assert!(
        logs.iter()
            .all(|l| !matches!(l.detail, Some(ActivityDetail::Text { delta: false }))),
        "assistant text should not double-emit after stream_event"
    );
    assert!(logs.iter().any(|l| matches!(
        &l.detail,
        Some(ActivityDetail::Thinking {
            delta: false,
            duration_ms: Some(_)
        })
    )));
    assert!(logs.iter().any(|l| matches!(
        &l.detail,
        Some(ActivityDetail::FileChanged { action, target_ref: Some(r), .. })
        if action == "write" && r == "tu-1"
    )));
    assert!(logs.iter().any(|l| matches!(
        &l.detail,
        Some(ActivityDetail::Substep { checklist: Some(items), .. })
        if items.len() == 2 && items[0].status == "completed" && items[1].status == "in_progress"
    )));
    let end_ok = logs
        .iter()
        .find(|l| {
            matches!(
                &l.detail,
                Some(ActivityDetail::Tool { call_id, phase, .. })
                if call_id == "tu-1" && phase == "end"
            )
        })
        .expect("paired success tool_result");
    if let Some(ActivityDetail::Tool {
        duration_ms,
        preview,
        exit_code,
        parent_call_id,
        ..
    }) = &end_ok.detail
    {
        assert!(duration_ms.is_some());
        assert_eq!(*exit_code, None);
        assert_eq!(parent_call_id.as_deref(), Some("parent-1"));
        assert!(preview.as_deref().unwrap().len() <= MAX_PREVIEW_BYTES);
    }
    assert!(logs.iter().any(|l| matches!(
        &l.detail,
        Some(ActivityDetail::Tool { call_id, phase, exit_code: Some(1), .. })
        if call_id == "tu-2" && phase == "end"
    )));
}

#[test]
fn codex_parses_reasoning_todos_file_changes_and_live_usage() {
    use super::{ActivityDetail, MAX_PREVIEW_BYTES};
    let mut p = parser("codex");
    p.line(r#"{"type":"item.started","item":{"id":"r1","type":"reasoning"}}"#);
    p.line(r#"{"type":"item.completed","item":{"id":"r1","type":"reasoning","text":"Checking files"}}"#);
    p.line(r#"{"type":"item.completed","item":{"id":"t1","type":"todo_list","items":[{"text":"Parse","completed":true},{"text":"Verify","completed":false}]}}"#);
    p.line(r#"{"type":"item.started","item":{"id":"c1","type":"command_execution","command":"cargo test"}}"#);
    let big = "a".repeat(3500);
    p.line(&format!(
            r#"{{"type":"item.completed","item":{{"id":"c1","type":"command_execution","command":"cargo test","status":"failed","exit_code":2,"aggregated_output":"{big}"}}}}"#
        ));
    p.line(r#"{"type":"item.completed","item":{"id":"f1","type":"file_change","changes":[{"kind":"add","path":"/x/study/a.md"}]}}"#);
    p.line(r#"{"type":"turn.completed","usage":{"input_tokens":50,"cached_input_tokens":10,"output_tokens":12}}"#);

    let logs = p.take_logs();
    let live_usage = p.take_usage().expect("expected codex live usage");
    assert_eq!(live_usage.input_tokens, 40);
    assert_eq!(live_usage.output_tokens, 12);
    assert_eq!(live_usage.cache_read_tokens, Some(10));

    assert!(logs.iter().any(|l| matches!(
        &l.detail,
        Some(ActivityDetail::Thinking {
            delta: false,
            duration_ms: Some(_)
        })
    ) && l.text == "Checking files"));
    assert!(logs.iter().any(|l| matches!(
        &l.detail,
        Some(ActivityDetail::Substep { checklist: Some(items), .. })
        if items.len() == 2 && items[0].status == "completed" && items[1].status == "pending"
    )));
    assert!(logs.iter().any(|l| matches!(
        &l.detail,
        Some(ActivityDetail::Tool { call_id, phase, .. })
        if call_id == "c1" && phase == "start"
    )));
    let end = logs
        .iter()
        .find(|l| {
            matches!(
                &l.detail,
                Some(ActivityDetail::Tool { call_id, phase, .. })
                if call_id == "c1" && phase == "end"
            )
        })
        .expect("command end event");
    if let Some(ActivityDetail::Tool {
        exit_code,
        duration_ms,
        preview,
        ..
    }) = &end.detail
    {
        assert_eq!(*exit_code, Some(2));
        assert!(duration_ms.is_some());
        assert!(preview.as_deref().unwrap().len() <= MAX_PREVIEW_BYTES);
    }
    assert!(logs.iter().any(|l| matches!(
        &l.detail,
        Some(ActivityDetail::FileChanged { action, path, .. })
        if action == "write" && path == "a.md"
    )));
}

#[test]
fn opencode_dedups_calls_tracks_times_reasoning_patches_and_usage() {
    use super::{ActivityDetail, MAX_PREVIEW_BYTES};
    let mut p = parser("opencode");
    p.line(r#"{"type":"step_start","sessionID":"s-9"}"#);
    p.line(
        r#"{"type":"reasoning","part":{"text":"Thinking hard","time":{"start":100,"end":350}}}"#,
    );
    p.line(r#"{"type":"tool_use","part":{"callID":"call-1","tool":"patch","state":{"status":"running","time":{"start":1000}}}}"#);
    let big_diff = "+".repeat(3000);
    p.line(&format!(
            r#"{{"type":"tool_use","part":{{"callID":"call-1","tool":"patch","state":{{"status":"completed","time":{{"start":1000,"end":1420}},"metadata":{{"diff":"{big_diff}","files":["/repo/study/ch1.md"]}}}}}}}}"#
        ));
    // Duplicate completed event for same callID must be ignored.
    p.line(r#"{"type":"tool_use","part":{"callID":"call-1","tool":"patch","state":{"status":"completed","time":{"start":1000,"end":1420}}}}"#);
    p.line(r#"{"type":"step_finish","part":{"reason":"stop","tokens":{"input":20,"output":5,"cache":{"read":8}}}}"#);

    let logs = p.take_logs();
    let usage = p.take_usage().expect("expected opencode step usage");
    assert_eq!(usage.input_tokens, 20);
    assert_eq!(usage.output_tokens, 5);
    assert_eq!(usage.cache_read_tokens, Some(8));
    assert_eq!(usage.tool_calls, Some(1));

    assert!(logs.iter().any(|l| matches!(
        &l.detail,
        Some(ActivityDetail::Thinking {
            delta: false,
            duration_ms: Some(250)
        })
    )));
    let ends: Vec<_> = logs
        .iter()
        .filter(|l| {
            matches!(
                &l.detail,
                Some(ActivityDetail::Tool { call_id, phase, .. })
                if call_id == "call-1" && phase == "end"
            )
        })
        .collect();
    assert_eq!(ends.len(), 1, "duplicate callID end must be deduped");
    if let Some(ActivityDetail::Tool {
        duration_ms,
        preview,
        ..
    }) = &ends[0].detail
    {
        assert_eq!(*duration_ms, Some(420));
        assert!(preview.as_deref().unwrap().len() <= MAX_PREVIEW_BYTES);
    }
    assert!(logs.iter().any(|l| matches!(
        &l.detail,
        Some(ActivityDetail::FileChanged { action, path, target_ref: Some(r) })
        if action == "patch" && path == "ch1.md" && r == "call-1"
    )));
}

#[test]
fn parser_dispatch_families_are_correct() {
    // Kilo shares the OpenCode parser.
    let mut kilo = parser("kilo");
    kilo.line(r#"{"type":"step_start","sessionID":"s-1"}"#);
    kilo.line(r#"{"type":"text","part":{"text":"hello"}}"#);
    let kilo = Parser::finish(kilo);
    assert_eq!(kilo.text, "hello");
    assert_eq!(kilo.session, "s-1");

    // Unknown ids fall back to the OpenCode parser.
    let mut unknown = parser("not-a-real-provider");
    unknown.line(r#"{"type":"text","part":{"text":"fallback"}}"#);
    assert_eq!(Parser::finish(unknown).text, "fallback");

    // Every plain-text adapter reports an empty run and strips ANSI.
    for id in ["aider", "goose", "crush", "amp", "deepseek", "hermes", "pi"] {
        let empty = Parser::finish(parser(id));
        assert!(empty.error.is_some(), "{id} should report empty output");
        let mut p = parser(id);
        p.line("\u{1b}[31mred\u{1b}[0m");
        assert_eq!(Parser::finish(p).text, "red", "{id}");
    }

    for id in ["qwen", "grok"] {
        let empty = Parser::finish(parser(id));
        assert!(
            empty.error.as_deref().is_some_and(|m| m.contains(id)),
            "{id} should label its empty error"
        );
    }
}

#[test]
fn json_agent_edge_cases() {
    // User-role messages never become the answer.
    let mut p = parser("qwen");
    p.line(r#"{"type":"message","role":"user","content":"ignore me"}"#);
    p.line(r#"{"type":"message","role":"assistant","content":"keep me"}"#);
    assert_eq!(Parser::finish(p).text, "keep me");

    // A null error is not fatal; a real error object is.
    let mut null_error = parser("grok");
    null_error.line(r#"{"text":"fine","error":null}"#);
    let null_error = Parser::finish(null_error);
    assert_eq!(null_error.text, "fine");
    assert!(null_error.error.is_none());

    let mut errored = parser("grok");
    errored.line(r#"{"error":{"message":"boom"}}"#);
    assert_eq!(Parser::finish(errored).error.as_deref(), Some("boom"));

    // Non-JSON lines mixed with events survive as text.
    let mut mixed = parser("qwen");
    mixed.line("plain note");
    mixed.line(r#"{"type":"result","result":"done"}"#);
    assert!(Parser::finish(mixed).text.contains("done"));
}

#[test]
fn parse_usage_maps_provider_aliases() {
    let usage = super::json_agent::parse_usage(&serde_json::json!({
        "prompt_tokens": 11,
        "completion_tokens": 4,
        "cached_tokens": 3,
        "cache_creation_input_tokens": 2
    }));
    assert_eq!(usage.input_tokens, 11);
    assert_eq!(usage.output_tokens, 4);
    assert_eq!(usage.cache_read_tokens, Some(3));
    assert_eq!(usage.cache_write_tokens, Some(2));
}
