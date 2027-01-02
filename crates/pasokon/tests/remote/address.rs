use pasokon::remote::address::{parse, saved};
use pasokon_core::ErrorCode;

const SCHEME: &str = "Enter an address that starts with https://.";
const INVALID: &str = "The address is not valid.";
const HTTPS_ONLY: &str = "Use an https address. Plain http only works for this Mac.";
const RELAY: &str = "Cua relay addresses do not work here.";

fn refused(input: &str, message: &str) {
    let error = parse(input).expect_err(input);
    assert_eq!(error.code, ErrorCode::InvalidInput, "{input}");
    assert_eq!(error.message, message, "{input}");
}

fn accepted(input: &str) -> String {
    let endpoint = parse(input).expect(input);
    saved(&endpoint)
}

#[test]
fn valid_addresses_normalize_and_keep_their_prefix() {
    for (input, want) in [
        ("https://remote.example", "https://remote.example/"),
        (
            "  https://Remote.Example:8443/Prefix/  ",
            "https://remote.example:8443/Prefix",
        ),
        (
            "HTTPS://remote.example/one/two",
            "https://remote.example/one/two",
        ),
        ("https://[::1]:9000/x", "https://[::1]:9000/x"),
        ("http://127.0.0.1:8080", "http://127.0.0.1:8080/"),
        ("HTTP://127.0.0.1:8080/api", "http://127.0.0.1:8080/api"),
        (
            "http://localhost:3211/prefix",
            "http://localhost:3211/prefix",
        ),
        ("http://[::1]:9000/x", "http://[::1]:9000/x"),
        ("https://example.com/a/b", "https://example.com/a/b"),
    ] {
        assert_eq!(accepted(input), want, "{input}");
    }
    let longest = format!("https://example.com/{}", "a".repeat(2048 - 20));
    assert_eq!(longest.len(), 2048);
    assert!(parse(&longest).is_ok());
    // Saved addresses are percent-encoded and must be readable after a restart.
    refused(
        &format!("https://example.com/{}", "漢".repeat(300)),
        INVALID,
    );
}

#[test]
fn scheme_and_length_rules_are_refused() {
    for input in [
        "",
        "   ",
        "example.com",
        "ftp://example.com",
        "http:/example.com",
        "https:example.com",
        "ws://127.0.0.1:9000",
    ] {
        refused(input, SCHEME);
    }
    refused(&format!("https://example.com/{}", "a".repeat(2030)), SCHEME);
    refused(&format!("https://example.com/{}", "a".repeat(2049)), SCHEME);
}

#[test]
fn user_info_queries_fragments_spaces_and_controls_are_invalid() {
    for input in [
        "https://example.com/?q=1",
        "https://example.com/#fragment",
        "https://example.com/a b",
        "https://example.com/a\tb",
        "https://example.com/a\nb",
        "https://example.com/a\x1fb",
        "https://user:pass@example.com",
        "https://user@example.com",
        "http://127.0.0.1@evil.test",
        "http://user@127.0.0.1:8080",
    ] {
        refused(input, INVALID);
    }
    let many = format!("https://example.com/{}", "a".repeat(2060));
    refused(&many, SCHEME);
}

#[test]
fn plain_http_only_works_for_this_mac() {
    for input in [
        "http://example.com",
        "HTTP://Example.COM",
        "http://localhost.evil.test",
        "http://127.0.0.1.evil.test",
        "http://127.0.0.2:8080",
        "http://[::2]:8080",
        "http://evil.test/prefix",
    ] {
        refused(input, HTTPS_ONLY);
    }
}

#[test]
fn relay_addresses_are_refused() {
    for input in [
        "https://relay.example/m/abc123",
        "https://example.com/m/machine-1",
        "https://example.com/m/machine-1/prefix",
        "http://localhost:3211/m/abc",
    ] {
        refused(input, RELAY);
    }
    assert!(parse("https://example.com/mine").is_ok());
    assert!(parse("https://example.com/api/m/abc").is_ok());
}
