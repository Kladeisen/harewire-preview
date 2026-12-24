//! Can plugins be swapped by config alone, and are misfits refused by name before anything runs?

mod common;
use common::*;
use std::fs;

const WRITE: &str = r#"{ tool = "file.write", args = { path = "out.txt", content = "hi" } }"#;
const PI_WRITE: &str =
    r#"{ calls = [{ tool = "file_write", args = { path = "out.txt", content = "hi" } }] }, { say = "finished" }"#;

#[test]
fn older_loops_can_still_finish_without_new_fields() {
    for version in ["1.0", "1.1"] {
        let plugin = any_plugin("[loop]", "test.loop", &format!("test.loop loop {version} legacy"));
        let testbed = Testbed::new("legacy").config(&[&plugin, GRANTS, SQLITE, TOOLS]).task("", 5, 60);
        let ran = testbed.run();
        assert_eq!(ran.code, 0, "{}{}", ran.err, ran.out);
        assert!(ran.out.contains("legacy"), "{}", ran.out);
    }
}

#[test]
fn only_new_snapshots_receive_a_recovery_revision() {
    for version in ["1.0", "1.1"] {
        let plugin = any_plugin("[snapshot]", "test.snap", &format!("test.snap snapshot {version}"));
        let testbed = Testbed::new("snap").config(&[&scripted(""), GRANTS, SQLITE, TOOLS, &plugin]);
        let config = harewire::load_config(&testbed.dir.join("harewire.toml")).unwrap();
        let mut snap = harewire_core::assembly::open_snapshot(&config, &harewire::plugins::registry()).unwrap();
        assert_eq!(snap.take(&testbed.ws(""), None).unwrap().at, 0);
        let recovered = snap.take_since(&testbed.ws(""), Some("x"), 7).unwrap();
        assert_eq!(recovered.at, if version == "1.0" { 0 } else { 7 });
        assert_eq!(recovered.skipped.is_empty(), version == "1.1");
    }
}

#[test]
fn loop_policy_and_store_swap_by_config_with_the_same_binary() {
    let loops = [("loop.scripted", scripted(WRITE)), ("loop.pi", pi(PI_WRITE))];
    let policies = [("policy.grants", true), ("policy.readonly", false)];
    let stores = [("store.sqlite", SQLITE), ("store.memory", "[store]\nuse = \"store.memory\"\n")];
    for (loop_id, the_loop) in &loops {
        for (policy, may_write) in policies {
            for (store, store_toml) in stores {
                let combo = format!("{loop_id} + {policy} + {store}");
                let testbed = Testbed::new("swap")
                    .config(&[the_loop, &format!("[policy]\nuse = \"{policy}\"\n"), store_toml, TOOLS])
                    .task(r#""file.write""#, 5, 60);
                let ran = testbed.run();
                assert_eq!(ran.code, 0, "{combo}: {}{}", ran.out, ran.err);
                let started = ran.out.lines().find(|l| l.contains("run.started")).unwrap();
                for plugin in [format!("loop={loop_id}@1."), format!("policy={policy}@1."), format!("store={store}@1.")]
                {
                    assert!(started.contains(&plugin), "{combo}: {started}");
                }
                // The policy plugin decided, whatever loop asked.
                assert_eq!(testbed.ws("out.txt").exists(), may_write, "{combo}");
                assert_eq!(ran.out.contains("tool.denied"), !may_write, "{combo}");
                // The store plugin decides whether the run can be read back by another process.
                let trace = testbed.call(&["trace", &ran.id()]);
                if store == "store.sqlite" {
                    assert!(trace.code == 0 && trace.out.contains("run.finished"), "{combo}: {}", trace.err);
                } else {
                    assert!(trace.code == 2 && trace.err.contains("no session"), "{combo}: {}", trace.err);
                }
            }
        }
    }
}

/// Refused with exit code 2, saying each of `words`, and nothing was run or stored.
fn refused(name: &str, parts: &[&str], words: &[&str]) {
    let testbed = Testbed::new(name).config(parts).task(r#""file.write""#, 5, 60);
    let ran = testbed.run();
    assert_eq!(ran.code, 2, "{name}: {}{}", ran.out, ran.err);
    for w in words {
        assert!(ran.err.contains(w), "{name}: no {w:?} in {}", ran.err);
    }
    assert!(ran.out.is_empty() && !testbed.ws("out.txt").exists(), "{name} ran something: {}", ran.out);
}

#[test]
fn wrong_contract_versions_are_refused_by_name() {
    let s = scripted(WRITE);
    for (slot, contract) in [("[[tool]]", "tool"), ("[policy]", "policy"), ("[store]", "store"), ("[loop]", "loop")] {
        let bad = any_plugin(slot, "x.future", &format!("x.future {contract} 2.0"));
        let parts: Vec<&str> = [(&s[..], "loop"), (GRANTS, "policy"), (SQLITE, "store"), (TOOLS, "")]
            .into_iter()
            .filter(|(_, c)| *c != contract)
            .map(|(p, _)| p)
            .chain([&bad[..]])
            .collect();
        let message =
            format!("{contract} plugin `x.future`: speaks {contract} 2.0, but this core needs {contract} 1.0");
        refused(contract, &parts, &[&message]);
    }
}

#[test]
fn missing_and_misfitting_plugins_are_all_named_at_once() {
    let impostor = any_plugin("[[tool]]", "x.tool", "y.tool tool");
    let wrong_kind = any_plugin("[[tool]]", "x.policy", "x.policy policy");
    let mute = any_plugin("[[tool]]", "x.mute", "x.mute tool 1.0 no-hello");
    let noisy = any_plugin("[[tool]]", "x.noisy", "x.noisy tool 1.0 garbage");
    let parts = [
        "[loop]\nuse = \"loop.nope\"\n[policy]\nuse = \"file.read\"\n",
        "[store]\nuse = \"store.memory\"\nconfig = { colour = \"red\" }\n",
        &impostor,
        &wrong_kind,
        &mute,
        &noisy,
        "[[tool]]\nuse = \"x.gone\"\ncommand = [\"no-such-program-anywhere\"]\n",
        "[[tool]]\nuse = \"file.read\"\n[[tool]]\nuse = \"file.read\"\n",
    ];
    refused(
        "misfits",
        &parts,
        &[
            "loop plugin `loop.nope`: no such built-in plugin",
            "policy plugin `file.read`: is a tool plugin, not a policy plugin",
            "store plugin `store.memory`: takes no `config`",
            "tool plugin `x.tool`: the program says it is `y.tool`",
            "tool plugin `x.policy`: is a policy plugin, not a tool plugin",
            "`x.mute` exited during `hello`",
            "`x.noisy` wrote something that is not JSON to stdout: this is not JSON",
            "tool plugin `x.gone`: cannot start `no-such-program-anywhere`",
            "tool plugin `file.read`: listed twice",
        ],
    );
    refused(
        "needs",
        &[&scripted(WRITE), GRANTS, SQLITE],
        &["loop plugin `loop.scripted`: needs a tool plugin (tool 1.0)"],
    );
    let keyed = pi("").replace("[loop.config]", "env = [\"HAREWIRE_TEST_UNSET\"]\n[loop.config]");
    refused(
        "env",
        &[&keyed, GRANTS, SQLITE, TOOLS],
        &["loop plugin `loop.pi`: needs environment variable HAREWIRE_TEST_UNSET"],
    );
}

#[test]
fn a_third_party_tool_works_through_config_alone() {
    let call = |text: &str| format!(r#"{{ tool = "acme.word-count", args = {{ text = "{text}" }} }}"#);
    let steps = [call("one two  three"), call(&"x".repeat(51))].join(", ");
    let testbed = Testbed::new("third").config(&[&scripted(&steps), GRANTS, SQLITE, &word_count()]).task(
        r#""acme.word-count""#,
        5,
        60,
    );
    let ran = testbed.run();
    assert_eq!(ran.code, 0, "{}{}", ran.out, ran.err);
    let events = testbed.events(&ran.id());
    let outputs: Vec<_> =
        events.iter().filter(|e| e.kind == "tool.outcome").map(|e| (&e.data["output"], &e.data["is_error"])).collect();
    assert_eq!(outputs, [(&"3".into(), &false.into()), (&"longer than 50 characters".into(), &true.into())]);

    // It is behind the same policy as every other tool.
    let testbed = testbed.task("", 5, 60);
    let ran = testbed.run();
    assert!(ran.out.contains("tool.denied") && !ran.out.contains("tool.intent"), "{}", ran.out);

    // And pi's loop can use it without knowing where it runs.
    let via_pi = pi(r#"{ calls = [{ tool = "acme_word-count", args = { text = "a b" } }] }, { say = "two" }"#);
    let testbed = testbed.config(&[&via_pi, GRANTS, SQLITE, &word_count()]).task(r#""acme.word-count""#, 5, 60);
    let ran = testbed.run();
    assert!(ran.out.contains("acme.word-count ok") && ran.out.contains("ms: 2"), "{}{}", ran.out, ran.err);
}

#[test]
fn policy_and_store_can_live_in_other_processes_too() {
    fs::create_dir_all(env!("CARGO_TARGET_TMPDIR")).unwrap();
    let steps = format!(r#"{WRITE}, {{ tool = "file.read", args = {{ path = "in.txt" }} }}"#);
    let policy = any_plugin("[policy]", "x.policy", "x.policy policy 1.4"); // a later minor version fits
    let store = any_plugin("[store]", "x.store", "x.store store");
    let testbed = Testbed::new("remote").config(&[&scripted(&steps), &policy, &store, TOOLS]).task(
        r#""file.write", "file.read""#,
        5,
        60,
    );
    fs::write(testbed.ws("in.txt"), "secret of the workspace").unwrap();
    let ran = testbed.run();
    assert_eq!(ran.code, 0, "{}{}", ran.out, ran.err);
    assert!(ran.out.contains("denied: only reading here") && !testbed.ws("out.txt").exists(), "{}", ran.out);
    assert!(ran.out.contains("DONE after 2 steps") && ran.out.contains("secret of the workspace"), "{}", ran.out);

    // A policy that dies mid-decision denies.
    let dead = any_plugin("[policy]", "x.policy", "x.policy policy 1.0 crash");
    let testbed = testbed.config(&[&scripted(WRITE), &dead, SQLITE, TOOLS]);
    let ran = testbed.run();
    assert!(ran.out.contains("denied: policy could not decide: plugin `x.policy` exited"), "{}", ran.out);
    assert!(!ran.out.contains("tool.intent") && !testbed.ws("out.txt").exists(), "{}", ran.out);
}

#[test]
fn a_tool_plugin_that_dies_mid_call_leaves_an_unknown_outcome() {
    let bad = any_plugin("[[tool]]", "x.tool", "x.tool tool 1.0 crash");
    let steps = r#"{ tool = "x.tool", args = {} }, { tool = "x.tool", args = {} }"#;
    let testbed = Testbed::new("dies").config(&[&scripted(steps), GRANTS, SQLITE, &bad]).task(r#""x.tool""#, 5, 60);
    let ran = testbed.run();
    let events = testbed.events(&ran.id());
    let unknown: Vec<_> = events.iter().filter(|e| e.kind == "tool.unknown").collect();
    assert_eq!(unknown.len(), 1, "{}", ran.out);
    assert!(
        unknown[0].data["output"].as_str().unwrap().contains("tool plugin fell over"),
        "stderr is kept: {}",
        ran.out
    );
    // The second call never reached it, so that one is a plain error, not a mystery.
    assert!(ran.out.contains("x.tool ERROR") && ran.out.contains("tool is not running"), "{}", ran.out);
}

/// The core stays a core: no plugin, provider or product is named in it, and it pulls in no such crate.
#[test]
fn the_core_knows_no_plugin() {
    let core = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../harewire-core");
    let toml = fs::read_to_string(core.join("Cargo.toml")).unwrap();
    let deps: Vec<_> = toml
        .split("[dependencies]")
        .nth(1)
        .unwrap()
        .lines()
        .filter_map(|l| l.split_once(" ="))
        .map(|(n, _)| n)
        .collect();
    assert_eq!(deps, ["serde", "serde_json", "windows-sys"]);
    let registry = harewire::plugins::registry();
    let ids: Vec<_> = registry.manifests().map(|m| m.id.clone()).collect();
    let words = ["loop.pi", "opencode", "openai", "anthropic", "sqlite", "cmd.exe", "node", "api_key", "prompt"];
    for file in fs::read_dir(core.join("src")).unwrap() {
        let path = file.unwrap().path();
        let text = fs::read_to_string(&path).unwrap().to_lowercase();
        for word in ids.iter().map(String::as_str).filter(|id| *id != "shell").chain(words) {
            assert!(!text.contains(word), "{} mentions {word}", path.display());
        }
    }
}
