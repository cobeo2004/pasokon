use pasokon_core::{MAX_MANIFEST_BYTES, Manifest, ReadyUrl, parse_manifest};
use serde_json::{Value, json};

fn parse(value: Value) -> Result<Manifest, Vec<String>> {
    parse_manifest(&serde_json::to_vec(&value).expect("json bytes"))
}

fn errors(value: Value) -> Vec<String> {
    match parse(value) {
        Ok(_) => panic!("expected manifest errors"),
        Err(errors) => errors,
    }
}

fn ready_url(text: &str) -> Result<ReadyUrl, Vec<String>> {
    parse(json!({"start": "true", "readyUrl": text}))
        .map(|manifest| manifest.ready_url.expect("ready url"))
}

#[test]
fn a_good_file_with_every_field_is_read() {
    let bytes = serde_json::to_vec(&json!({
        "$schema": "https://example.test/pasokon.json",
        "setup": ["npm install", "cp .env.example .env"],
        "start": "npm run dev",
        "readyUrl": "http://localhost:3000/app?x=1",
        "previewPort": 4173,
        "credentials": ["API_KEY", "db.password-1", "A B"]
    }))
    .expect("json bytes");
    let manifest = parse_manifest(&bytes).expect("good manifest");
    assert_eq!(manifest.setup, vec!["npm install", "cp .env.example .env"]);
    assert_eq!(manifest.start.as_deref(), Some("npm run dev"));
    let url = manifest.ready_url.as_ref().expect("ready url");
    assert!(!url.https);
    assert_eq!(url.host, "localhost");
    assert_eq!(url.port, 3000);
    assert_eq!(url.path, "/app?x=1");
    assert_eq!(url.text(), "http://localhost:3000/app?x=1");
    assert_eq!(manifest.preview_port, Some(4173));
    assert_eq!(
        manifest.credentials,
        vec!["API_KEY", "db.password-1", "A B"]
    );
    let debug = format!("{manifest:?}");
    for marker in ["npm install", "npm run dev", "localhost", "API_KEY"] {
        assert!(
            !debug.contains(marker),
            "manifest debug leaked {marker}: {debug}"
        );
    }
}

#[test]
fn an_empty_object_has_no_fields() {
    let manifest = parse(json!({})).expect("empty manifest");
    assert!(manifest.setup.is_empty());
    assert_eq!(manifest.start, None);
    assert_eq!(manifest.ready_url, None);
    assert_eq!(manifest.preview_port, None);
    assert!(manifest.credentials.is_empty());
}

#[test]
fn broken_json_and_non_objects_are_reported() {
    let error = parse_manifest(b"{").expect_err("broken json");
    assert_eq!(error.len(), 1);
    assert!(
        error[0].starts_with("The file is not valid JSON (line "),
        "{error:?}"
    );
    assert!(error[0].contains(", column "), "{error:?}");
    let error = parse_manifest(&[0xff, 0xfe, 0xfd]).expect_err("not utf8");
    assert_eq!(error.len(), 1);
    assert!(
        error[0].starts_with("The file is not valid JSON (line "),
        "{error:?}"
    );
    assert_eq!(
        errors(json!([])),
        vec!["The file must hold one JSON object."]
    );
    assert_eq!(
        errors(json!("text")),
        vec!["The file must hold one JSON object."]
    );
    assert_eq!(
        errors(json!(42)),
        vec!["The file must hold one JSON object."]
    );
    assert_eq!(MAX_MANIFEST_BYTES, 65_536);
}

#[test]
fn every_field_rule_has_its_sentence() {
    assert_eq!(errors(json!({"$schema": 1})), vec!["$schema must be text."]);
    assert_eq!(
        errors(json!({"setup": 3})),
        vec!["setup must be a command or a list of 1 to 10 commands."]
    );
    assert_eq!(
        errors(json!({"setup": []})),
        vec!["setup must be a command or a list of 1 to 10 commands."]
    );
    let eleven: Vec<&str> = vec!["true"; 11];
    assert_eq!(
        errors(json!({"setup": eleven})),
        vec!["setup must be a command or a list of 1 to 10 commands."]
    );
    assert_eq!(
        errors(json!({"setup": ""})),
        vec!["setup must be a command of 1 to 4096 characters."]
    );
    assert_eq!(
        errors(json!({"setup": ["true", "  \t\n"]})),
        vec!["setup[1] must be a command of 1 to 4096 characters."]
    );
    assert_eq!(
        errors(json!({"setup": ["true", 9]})),
        vec!["setup[1] must be a command of 1 to 4096 characters."]
    );
    assert_eq!(
        errors(json!({"setup": "a\0b"})),
        vec!["setup must be a command of 1 to 4096 characters."]
    );
    assert_eq!(
        errors(json!({"start": 4})),
        vec!["start must be a command of 1 to 4096 characters."]
    );
    let long = "x".repeat(4_097);
    assert_eq!(
        errors(json!({"setup": [long]})),
        vec!["setup[0] must be a command of 1 to 4096 characters."]
    );
    assert_eq!(
        errors(json!({"readyUrl": "http://example.com"})),
        vec![
            "readyUrl must be an http or https address on localhost or 127.0.0.1.",
            "readyUrl needs start."
        ]
    );
    assert_eq!(
        errors(json!({"readyUrl": "http://localhost:3000"})),
        vec!["readyUrl needs start."]
    );
    assert_eq!(
        errors(json!({"previewPort": 1023})),
        vec!["previewPort must be a whole number from 1024 to 49151."]
    );
    assert_eq!(
        errors(json!({"previewPort": 49152})),
        vec!["previewPort must be a whole number from 1024 to 49151."]
    );
    assert_eq!(
        errors(json!({"previewPort": 1024.5})),
        vec!["previewPort must be a whole number from 1024 to 49151."]
    );
    assert_eq!(
        errors(json!({"previewPort": "3000"})),
        vec!["previewPort must be a whole number from 1024 to 49151."]
    );
    assert!(
        parse(json!({"previewPort": 1024})).is_ok(),
        "boundary is valid"
    );
    assert!(parse(json!({"previewPort": 49151})).is_ok());
    let many: Vec<String> = (0..21).map(|index| format!("name{index}")).collect();
    let too_long = "x".repeat(65);
    for credentials in [
        json!("API_KEY"),
        json!(many),
        json!(["a", "a"]),
        json!(["a/b"]),
        json!([" leading"]),
        json!(["trailing "]),
        json!([""]),
        json!([65]),
        json!([too_long]),
    ] {
        assert_eq!(
            errors(json!({"credentials": credentials})),
            vec!["credentials must be a list of up to 20 different names."]
        );
    }
    assert!(parse(json!({"credentials": ["A-Z_a.z-1", "Two Words"]})).is_ok());
    assert!(parse(json!({"credentials": []})).is_ok());
}

#[test]
fn five_of_seven_problems_are_reported_in_field_order() {
    let errors = errors(json!({
        "$schema": 1,
        "setup": [],
        "start": 5,
        "readyUrl": "http://evil.test",
        "previewPort": 3,
        "credentials": "API_KEY",
        "mystery": true
    }));
    assert_eq!(
        errors,
        vec![
            "$schema must be text.",
            "setup must be a command or a list of 1 to 10 commands.",
            "start must be a command of 1 to 4096 characters.",
            "readyUrl must be an http or https address on localhost or 127.0.0.1.",
            "readyUrl needs start.",
        ]
    );
}

#[test]
fn unknown_names_are_cut_to_forty_characters_and_cleaned() {
    let long = "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ";
    let cut = errors(json!({long: 1}));
    assert_eq!(
        cut,
        vec!["abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMN is not a known field."]
    );
    let cleaned = errors(json!({"x\u{0007}\u{00e9}rest": 1}));
    assert_eq!(cleaned, vec!["x??rest is not a known field."]);
    let printable = errors(json!({"a\u{0001}b\u{001f}c\u{007f}d\u{1f600}e": 1}));
    assert_eq!(printable, vec!["a?b?c?d?e is not a known field."]);
}

#[test]
fn no_value_of_the_file_is_repeated_in_a_sentence() {
    let marker = "MARKER-NEVER-REPEAT-9381";
    let errors = errors(json!({
        "$schema": marker,
        "setup": [marker, 5],
        "start": format!("   {marker}   "),
        "readyUrl": format!("http://evil.test/{marker}"),
        "previewPort": marker,
        "credentials": [marker, format!("{marker}/{marker}")],
        "unknown": marker
    }));
    assert!(!errors.is_empty());
    for sentence in &errors {
        assert!(!sentence.contains(marker), "value leaked: {sentence}");
    }
}

#[test]
fn good_ready_urls_are_accepted_and_written_back() {
    let cases = [
        (
            "http://localhost",
            false,
            "localhost",
            80,
            "/",
            "http://localhost/",
        ),
        (
            "https://localhost:8443/x?y=1",
            true,
            "localhost",
            8443,
            "/x?y=1",
            "https://localhost:8443/x?y=1",
        ),
        (
            "HTTP://LOCALHOST:80",
            false,
            "localhost",
            80,
            "/",
            "http://localhost/",
        ),
        (
            "http://127.0.0.1:8080",
            false,
            "127.0.0.1",
            8080,
            "/",
            "http://127.0.0.1:8080/",
        ),
        (
            "https://127.0.0.1:443/p",
            true,
            "127.0.0.1",
            443,
            "/p",
            "https://127.0.0.1/p",
        ),
        (
            "http://localhost:3000?query=1",
            false,
            "localhost",
            3000,
            "/?query=1",
            "http://localhost:3000/?query=1",
        ),
        (
            "http://localhost:3000/PaTh?X=Y",
            false,
            "localhost",
            3000,
            "/PaTh?X=Y",
            "http://localhost:3000/PaTh?X=Y",
        ),
        (
            "http://localhost:1",
            false,
            "localhost",
            1,
            "/",
            "http://localhost:1/",
        ),
        (
            "http://localhost:65535",
            false,
            "localhost",
            65535,
            "/",
            "http://localhost:65535/",
        ),
        (
            "http://localhost/",
            false,
            "localhost",
            80,
            "/",
            "http://localhost/",
        ),
        (
            "http://localhost?x=1",
            false,
            "localhost",
            80,
            "/?x=1",
            "http://localhost/?x=1",
        ),
    ];
    for (input, https, host, port, path, text) in cases {
        let url = ready_url(input).unwrap_or_else(|errors| panic!("{input}: {errors:?}"));
        assert_eq!(url.https, https, "{input}");
        assert_eq!(url.host, host, "{input}");
        assert_eq!(url.port, port, "{input}");
        assert_eq!(url.path, path, "{input}");
        assert_eq!(url.text(), text, "{input}");
    }
}

#[test]
fn bad_ready_urls_are_refused() {
    let long = format!("http://localhost/{}", "a".repeat(2_100));
    let bad = [
        "http://example.com",
        "http://localhost.evil.com",
        "http://127.0.0.1.nip.io",
        "http://localhoste",
        "http://127.0.0.2",
        "http://user@localhost",
        "http://localhost@evil.com",
        "http://[::1]:3000",
        "http://::1",
        "http://localhost:0",
        "http://localhost:65536",
        "http://localhost:",
        "http://localhost:/",
        "http://localhost:3000/#top",
        "http://localhost:3000\\x",
        "ftp://localhost",
        "ws://localhost",
        "localhost:3000",
        "http://localhost:3000/a b",
        "http://localhost:3000/é",
        "http://localhost:3000:4000",
        "http://localhost:3000foo",
        "http://",
        "http://localhost\n",
        long.as_str(),
    ];
    for input in bad {
        assert!(ready_url(input).is_err(), "{input:?} should be refused");
    }
}
