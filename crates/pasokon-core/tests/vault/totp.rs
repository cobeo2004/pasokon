use pasokon_core::vault::{code, seconds_left};
use pasokon_core::{ErrorCode, Private};

const RFC_SECRET: &str = "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ";

fn shown(secret: &str, unix_seconds: u64) -> String {
    code(secret, unix_seconds).unwrap().expose().to_string()
}

#[test]
fn rfc_6238_sha1_table_cut_to_six_digits() {
    let cases = [
        (59, "287082"),
        (1_111_111_109, "081804"),
        (1_111_111_111, "050471"),
        (1_234_567_890, "005924"),
        (2_000_000_000, "279037"),
        (20_000_000_000, "353130"),
    ];
    for (time, expected) in cases {
        assert_eq!(shown(RFC_SECRET, time), expected, "time {time}");
    }
}

#[test]
fn leading_zeros_are_kept() {
    assert_eq!(shown(RFC_SECRET, 1_111_111_111), "050471");
    assert_eq!(shown(RFC_SECRET, 1_234_567_890), "005924");
}

#[test]
fn seconds_left_counts_down_from_thirty() {
    assert_eq!(seconds_left(0), 30);
    assert_eq!(seconds_left(0), 30);
    assert_eq!(seconds_left(29), 1);
    assert_eq!(seconds_left(30), 30);
    assert_eq!(seconds_left(31), 29);
    assert_eq!(seconds_left(59), 1);
    assert_eq!(seconds_left(60), 30);
    assert_eq!(seconds_left(1_000_000_000), 30 - 1_000_000_000 % 30);
}

#[test]
fn a_window_steps_at_thirty_seconds() {
    assert_eq!(shown(RFC_SECRET, 29), shown(RFC_SECRET, 0));
    assert_eq!(shown(RFC_SECRET, 30), shown(RFC_SECRET, 59));
    assert_ne!(shown(RFC_SECRET, 30), shown(RFC_SECRET, 29));
    assert_eq!(seconds_left(29), 1);
    assert_eq!(seconds_left(30), 30);
}

#[test]
fn base32_lengths_that_are_not_a_multiple_of_eight_work() {
    for length in [16, 18, 20, 23, 24, 32, 128] {
        let secret = "A".repeat(length);
        let value = code(&secret, 59).unwrap_or_else(|e| panic!("length {length}: {e:?}"));
        assert_eq!(value.expose().len(), 6, "length {length}");
        assert!(value.expose().bytes().all(|byte| byte.is_ascii_digit()));
    }
    let twenty = format!("{}Q", "7".repeat(19));
    assert_ne!(
        code(&"B".repeat(16), 59).unwrap().expose(),
        code(&twenty, 59).unwrap().expose()
    );
}

#[test]
fn leftover_bits_that_do_not_fit_are_refused() {
    let good = format!("{}A", "A".repeat(17));
    assert!(code(&good, 0).is_ok());
    assert!(code(&"A".repeat(20), 0).is_ok());
    assert!(code(&"A".repeat(23), 0).is_ok());
    for bad in [
        format!("{}B", "A".repeat(17)),
        format!("{}B", "A".repeat(19)),
        "A".repeat(22),
        "A".repeat(17),
        "A".repeat(19),
    ] {
        let error = code(&bad, 0).unwrap_err();
        assert_eq!(error.code, ErrorCode::InvalidInput, "{bad}");
    }
}

#[test]
fn bad_secrets_are_invalid_input_without_their_text() {
    for bad in [
        "".to_string(),
        "A".repeat(15),
        "A".repeat(129),
        "gezdgnbvgy3tqojq".to_string(),
        "GEZD GNBV GY3T QOJQ".to_string(),
        "GEZDGNBVGY3TQOJQ=".to_string(),
        "GEZDGNBVGY3TQOJ0".to_string(),
        "GEZDGNBVGY3TQOJ1".to_string(),
        "GEZDGNBVGY3TQOJ8".to_string(),
        "GEZDGNBVGY3TQOJ9".to_string(),
        "GEZDGNBVGY3TQOJ-".to_string(),
        "GEZDGNBVGY3TQOJ\u{00e9}".to_string(),
        "GEZDGNBV\nGY3TQOJQ".to_string(),
    ] {
        let error = code(&bad, 59).unwrap_err();
        assert_eq!(error.code, ErrorCode::InvalidInput);
        assert_eq!(error.message, "That is not a valid authenticator secret.");
        let debug = format!("{error:?}");
        if bad.len() >= 4 {
            assert!(!debug.contains(&bad), "error debug holds the secret");
            assert!(!error.message.contains(&bad), "message holds the secret");
        }
    }
}

#[test]
fn debug_shows_neither_the_code_nor_the_secret() {
    let value: Private = code(RFC_SECRET, 59).unwrap();
    let debug = format!("{value:?}");
    assert_eq!(debug, "[private]");
    assert!(!debug.contains("287082"));
    assert!(!debug.contains(RFC_SECRET));
    assert!(!format!("{value:?}").contains(value.expose()));
}
