use pasokon::remote::RemoteToken;
use pasokon_core::ErrorCode;

const INVALID: &str = "The token is not valid.";

fn parse(input: &str) -> RemoteToken {
    RemoteToken::parse(input).expect("valid token")
}

fn refused(input: &str) {
    let error = RemoteToken::parse(input).expect_err("token must be refused");
    assert_eq!(error.code, ErrorCode::InvalidInput);
    assert_eq!(error.message, INVALID);
}

#[test]
fn tokens_trim_and_accept_visible_ascii() {
    assert_eq!(parse("  secret-token  ").expose(), "secret-token");
    assert_eq!(parse(&"a".repeat(4096)).expose().len(), 4096);
    assert_eq!(parse("!~").expose(), "!~");
    let trimmed = parse("\t\ntoken\n\t");
    assert_eq!(trimmed.expose(), "token");
    assert_eq!(format!("{trimmed:?}"), "RemoteToken");
    assert!(!format!("{trimmed:?}").contains("token"));
}

#[test]
fn empty_whitespace_controls_and_long_tokens_are_refused() {
    for input in [
        "",
        "   ",
        "\t\n",
        "a b",
        "a\tb",
        "a\nb",
        "a\rb",
        "a\x1fb",
        "a\x7fb",
        "caf\u{e9}",
        "to\u{00a0}ken",
    ] {
        refused(input);
    }
    refused(&"a".repeat(4097));
}
