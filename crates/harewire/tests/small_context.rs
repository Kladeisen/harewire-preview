//! Default agent's check of the merged fixes: a small local model must not be asked for more output than it has room for.
mod common;
use common::*;
use serde_json::{Value, json};

#[test]
fn the_default_output_limit_fits_a_small_context() {
    let mut asked = vec![];
    for engine in ["loop.native", "loop.pi"] {
        let (url, seen) = fake_provider(vec![answer("ok", &[])]);
        let config = on_model(engine, &url, "context = 16000").replace("max_output = 1000\n", "");
        let testbed = Testbed::new("small").config(&[&config, GRANTS, SQLITE, TOOLS]);
        let testbed = testbed.task("", 4, 30);
        let ran = testbed.run();
        assert_eq!(ran.code, 0, "{engine}: {} {}", ran.out, ran.err);
        asked.push((engine, sent(&seen, 0)["max_tokens"].clone()));
    }
    assert!(
        asked.iter().all(|(_, n)| n.as_u64().is_some_and(|n| n < 16000)),
        "asked a 16,000 token model for {asked:?}"
    );
}

/// Refuse the sixth request once. The seventh can only succeed if the loop spends a new step.
fn after_five_reads(status: u16, error: Value, should_shorten: bool) {
    let mut replies = vec![answer("", &[read("notes")]); 5];
    replies.push((status, "application/json", error.to_string()));
    replies.push(answer("It fits.", &[]));
    let (url, seen) = fake_provider(replies);
    let testbed = Testbed::new("overflow").config(&[&on_model("loop.native", &url, ""), GRANTS, SQLITE, TOOLS]).task(
        r#""file.read""#,
        7,
        30,
    );
    let notes = "long line of notes\n".repeat(1200);
    std::fs::write(testbed.ws("notes"), &notes).unwrap();
    let ran = testbed.run();
    let events = testbed.events(&ran.id());
    let count = |kind: &str| events.iter().filter(|e| e.kind == kind).count();
    assert_eq!(count("tool.intent"), 5, "{}", ran.out);
    let expected = format!("{notes}[1200 lines, 4800 words]");
    assert_eq!(events.iter().filter(|e| e.kind == "tool.outcome" && e.data["output"] == expected).count(), 5);
    let before = &sent(&seen, 5)["messages"];
    assert_eq!(before.as_array().unwrap().iter().filter(|m| m["role"] == "tool").count(), 5);
    let requests = seen.lock().unwrap().len();
    assert_eq!(count("step"), requests);
    if should_shorten {
        assert_eq!(ran.code, 0, "{error}: {}{}", ran.out, ran.err);
        assert_eq!(requests, 7);
        let after = &sent(&seen, 6)["messages"];
        assert!(after.to_string().len() < before.to_string().len(), "{error}");
        assert_eq!(events.last().unwrap().data["text"], "It fits.");
    } else {
        assert_eq!(ran.code, 1, "{}", ran.out);
        assert!(ran.out.contains("HTTP 400") && ran.out.contains("unknown parameter"), "{}", ran.out);
        assert_eq!(requests, 6);
    }
}

#[test]
fn native_shortens_when_input_exceeds_the_context_window() {
    let message = "Your input exceeds the context window of this model. Please adjust your input and try again.";
    after_five_reads(400, json!({"error":{"message":message}}), true);
}

#[test]
fn native_shortens_when_input_exceeds_the_available_context_size() {
    let message = "request (12345 tokens) exceeds the available context size (8192 tokens)";
    after_five_reads(400, json!({"error":{"code":400, "message":message}}), true);
}

#[test]
fn native_reads_the_context_code_even_with_a_message() {
    let error = json!({"code":"context_length_exceeded", "message":"Please adjust your input."});
    after_five_reads(400, json!({"error":error}), true);
    after_five_reads(413, error, true);
}

#[test]
fn native_still_shortens_known_overflows_and_stops_on_an_unrelated_400() {
    for message in ["maximum context length is 8192 tokens", "prompt is too long: 9000 tokens"] {
        after_five_reads(400, json!({"error":{"message":message}}), true);
    }
    after_five_reads(400, json!({"error":{"code":"invalid_request_error", "message":"unknown parameter"}}), false);
}
