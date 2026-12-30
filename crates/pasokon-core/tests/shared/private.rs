use pasokon_core::Private;

#[test]
fn private_debug_prints_only_the_placeholder() {
    let value = Private::new("secret text");
    assert_eq!(value.expose(), "secret text");
    assert_eq!(format!("{value:?}"), "[private]");
    assert!(!format!("{value:?}").contains("secret"));
}

#[test]
fn private_serializes_transparently() {
    let value = Private::new("abc");
    let json = serde_json::to_string(&value).unwrap();
    assert_eq!(json, "\"abc\"");
    let back: Private = serde_json::from_str(&json).unwrap();
    assert_eq!(back, value);
}
