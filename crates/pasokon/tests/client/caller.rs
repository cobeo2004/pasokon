use std::collections::HashMap;
use std::ffi::OsString;
use std::os::unix::ffi::OsStringExt;
use std::path::{Path, PathBuf};

use pasokon::client::{agent, space};
use serde_json::json;

fn lookup<'a>(pairs: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<String> + 'a {
    move |name: &str| {
        pairs
            .iter()
            .find(|(key, _)| *key == name)
            .map(|(_, value)| (*value).to_string())
    }
}

#[test]
fn agent_id_falls_back_through_valid_values_only() {
    let value = agent(lookup(&[]));
    assert_eq!(value.id, "cli");
    assert_eq!(value.label, "Agent");
    assert_ne!(value.id, std::process::id().to_string());

    let both = [
        ("PASOKON_AGENT_ID", "first.id_1"),
        ("ORCA_AGENT_SESSION_ID", "second-id"),
    ];
    assert_eq!(agent(lookup(&both)).id, "first.id_1");

    let orca = [("ORCA_AGENT_SESSION_ID", "orca-1")];
    assert_eq!(agent(lookup(&orca)).id, "orca-1");

    for bad in ["", "bad id", "bad/id", "bad\n", "ümlaut"] {
        let pairs = [
            ("PASOKON_AGENT_ID", bad),
            ("ORCA_AGENT_SESSION_ID", "orca-ok"),
        ];
        assert_eq!(
            agent(lookup(&pairs)).id,
            "orca-ok",
            "PASOKON_AGENT_ID {bad:?} must be skipped"
        );
    }

    let longest = "a".repeat(128);
    let accepted = [("PASOKON_AGENT_ID", longest.as_str())];
    assert_eq!(agent(lookup(&accepted)).id, longest);
    let too_long = "a".repeat(129);
    let refused = [("PASOKON_AGENT_ID", too_long.as_str())];
    assert_eq!(agent(lookup(&refused)).id, "cli");

    let mut map = HashMap::new();
    map.insert("PASOKON_AGENT_ID".to_string(), "from-map".to_string());
    assert_eq!(agent(|name| map.get(name).cloned()).id, "from-map");

    let fallback = pasokon::client::agent_with_fallback(lookup(&[]), "mcp-42");
    assert_eq!(fallback.id, "mcp-42");
    assert_eq!(fallback.label, "Agent");
    let env = [("ORCA_AGENT_SESSION_ID", "orca-2")];
    assert_eq!(
        pasokon::client::agent_with_fallback(lookup(&env), "mcp-42").id,
        "orca-2"
    );
}

#[test]
fn agent_label_falls_back_on_unusable_values() {
    assert_eq!(
        agent(lookup(&[("PASOKON_AGENT_LABEL", "Build bot")])).label,
        "Build bot"
    );
    assert_eq!(
        agent(lookup(&[("PASOKON_AGENT_LABEL", &"a".repeat(80))])).label,
        "a".repeat(80)
    );
    assert_eq!(
        agent(lookup(&[("PASOKON_AGENT_LABEL", "Jöhn 🤖")])).label,
        "Jöhn 🤖"
    );
    for bad in ["", &"a".repeat(81), "line\nbreak", "tab\there", "nul\0"] {
        assert_eq!(
            agent(lookup(&[("PASOKON_AGENT_LABEL", bad)])).label,
            "Agent",
            "label {bad:?} must be refused"
        );
    }
}

#[test]
fn space_sends_only_present_parts() {
    let none = space(lookup(&[]), None, None);
    assert_eq!(serde_json::to_value(&none).expect("json"), json!({}));

    let id = space(lookup(&[]), Some("0123456789abcdef"), None);
    assert_eq!(
        serde_json::to_value(&id).expect("json"),
        json!({"id": "0123456789abcdef"})
    );

    let env_empty = space(lookup(&[("PASOKON_SPACE_ID", "")]), None, None);
    assert_eq!(serde_json::to_value(&env_empty).expect("json"), json!({}));

    let env = space(
        lookup(&[("PASOKON_SPACE_ID", "aaaaaaaaaaaaaaaa")]),
        None,
        None,
    );
    assert_eq!(
        serde_json::to_value(&env).expect("json"),
        json!({"env": "aaaaaaaaaaaaaaaa"})
    );

    let cwd = space(lookup(&[]), None, Some(Path::new("/tmp/work")));
    assert_eq!(
        serde_json::to_value(&cwd).expect("json"),
        json!({"cwd": "/tmp/work"})
    );

    let all = space(
        lookup(&[("PASOKON_SPACE_ID", "env-id")]),
        Some("id"),
        Some(Path::new("/w")),
    );
    assert_eq!(
        serde_json::to_value(&all).expect("json"),
        json!({"id": "id", "env": "env-id", "cwd": "/w"})
    );

    let raw = OsString::from_vec(vec![b'/', 0xff]);
    let bad = PathBuf::from(raw);
    let no_cwd = space(lookup(&[]), None, Some(bad.as_path()));
    assert_eq!(serde_json::to_value(&no_cwd).expect("json"), json!({}));
}
