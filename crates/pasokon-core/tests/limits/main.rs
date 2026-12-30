use pasokon_core::{ErrorCode, Limits, LiveSpace, Power, SpaceId};

fn id(number: u64) -> SpaceId {
    SpaceId::from_bytes(number.to_be_bytes())
}

fn live(number: u64, power: Power, memory_mb: u64) -> LiveSpace {
    LiveSpace {
        id: id(number),
        power,
        memory_mb,
    }
}

fn assert_validate_error(limits: &Limits, field: &str, min: &str, max: &str) {
    let error = limits.validate().unwrap_err();
    assert_eq!(error.code, ErrorCode::InvalidInput);
    assert!(error.message.contains(field), "{}", error.message);
    assert!(error.message.contains(min), "{}", error.message);
    assert!(error.message.contains(max), "{}", error.message);
}

mod files;
mod idle;
mod settings;
mod start_gate;
