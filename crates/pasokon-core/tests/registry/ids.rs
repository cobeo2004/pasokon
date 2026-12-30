use pasokon_core::{Backend, ErrorCode, Guest, SpaceId};
use serde_json::json;

#[test]
fn space_id_formats_parses_and_round_trips() {
    let space = SpaceId::from_bytes([0x01, 0x23, 0x45, 0x67, 0x89, 0xab, 0xcd, 0xef]);
    assert_eq!(space.to_string(), "0123456789abcdef");
    assert_eq!(space.container_name(), "pasokon-0123456789abcdef");
    assert_eq!(SpaceId::parse("0123456789abcdef").unwrap(), space);
    assert_eq!(
        SpaceId::from_container_name("pasokon-0123456789abcdef"),
        Some(space)
    );

    for bad in [
        "",
        "0123456789abcde",
        "0123456789abcdef0",
        "0123456789ABCDEF",
        "0123456789abcdeg",
        "0123456789abcde ",
        " 123456789abcdef",
        "0123456789abcdeé",
    ] {
        let error = SpaceId::parse(bad).unwrap_err();
        assert_eq!(error.code, ErrorCode::InvalidInput);
        assert_eq!(
            SpaceId::from_container_name(&format!("pasokon-{bad}")),
            None
        );
    }
    for bad in [
        "",
        "pasokon-",
        "pasokon-0123456789abcde",
        "pasokon-0123456789abcdef0",
        "pasokon-0123456789ABCDEF",
        "xpasokon-0123456789abcdef",
        "PASOKON-0123456789abcdef",
        "pasokon-0123456789abcdeg",
        "pasokon-0123456789abcdef-extra",
    ] {
        assert_eq!(SpaceId::from_container_name(bad), None);
    }

    let json = serde_json::to_string(&space).unwrap();
    assert_eq!(json, "\"0123456789abcdef\"");
    let back: SpaceId = serde_json::from_str(&json).unwrap();
    assert_eq!(back, space);
    for bad in [
        "\"0123456789ABCDEF\"",
        "\"0123456789abcde\"",
        "\"not-an-id\"",
        "123",
        "null",
    ] {
        assert!(serde_json::from_str::<SpaceId>(bad).is_err());
    }
}

#[test]
fn backend_and_guest_serialize_to_snake_case_names() {
    assert_eq!(
        serde_json::to_value(Backend::Docker).unwrap(),
        json!("docker")
    );
    assert_eq!(
        serde_json::to_value(Backend::Remote).unwrap(),
        json!("remote")
    );
    assert_eq!(serde_json::to_value(Backend::Lume).unwrap(), json!("lume"));
    assert_eq!(serde_json::to_value(Guest::Linux).unwrap(), json!("linux"));
    assert_eq!(serde_json::to_value(Guest::Macos).unwrap(), json!("macos"));
    assert_eq!(
        serde_json::to_value(Guest::Windows).unwrap(),
        json!("windows")
    );
}
