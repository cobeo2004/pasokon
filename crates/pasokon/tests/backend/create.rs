use std::collections::HashMap;

use bollard::models::{PortBinding, PortMap};
use pasokon::backend::cua::create::{DESKTOP_IMAGE, network_protected, space_options};
use pasokon::backend::{CreatePhase, CreateProgress, CreateRequest};
use pasokon_core::SpaceId;

fn id() -> SpaceId {
    SpaceId::from_bytes([1, 2, 3, 4, 5, 6, 7, 8])
}

#[test]
fn create_options_are_exact_and_leave_the_firewall_on() {
    let request = CreateRequest {
        id: id(),
        memory_mb: 2048,
    };
    let options = space_options(&request);
    assert_eq!(options.image.as_deref(), Some(DESKTOP_IMAGE));
    assert_eq!(
        DESKTOP_IMAGE,
        "ghcr.io/trycua/linux:24.04@sha256:ba25cc7555f4d8e84f4df46244ff50ed376c83de27bed8eeec04a586af7ade26"
    );
    assert_eq!(options.on.as_deref(), Some("local"));
    assert_eq!(options.kind.as_deref(), Some("container"));
    assert_eq!(options.runtime.as_deref(), Some("runc"));
    assert_eq!(options.name, Some(request.id.container_name()));
    assert_eq!(options.create_id, Some(request.id.container_name()));
    assert_eq!(options.cpus, Some(2));
    assert_eq!(options.memory_mb, Some(2048));
    assert_eq!(options.timeout_ms, Some(600_000));
    assert_eq!(options.wait, Some(true));
    assert!(!options.reuse);
    assert_eq!(options.network, None);
    assert_eq!(options.network_settings, None);
    assert_eq!(options.egress, None);
    assert!(options.labels.is_empty());
    assert_eq!(options.command, None);
    assert_eq!(options.profile, None);
}

#[test]
fn cua_phase_strings_map_in_order_and_unknown_ones_are_ignored() {
    let cases = [
        ("preparing", CreatePhase::Preparing),
        ("pulling", CreatePhase::Pulling),
        ("creating", CreatePhase::Creating),
        ("booting", CreatePhase::Booting),
        ("waiting_for_services", CreatePhase::WaitingForServices),
        ("connecting", CreatePhase::Connecting),
        ("ready", CreatePhase::Ready),
    ];
    for (text, phase) in cases {
        assert_eq!(CreatePhase::from_cua(text), Some(phase));
    }
    for text in ["building", "unknown", "", "Ready"] {
        assert_eq!(CreatePhase::from_cua(text), None);
        assert_eq!(CreateProgress::from_cua(text, Some(0.5)), None);
    }
}

#[test]
fn progress_fractions_are_clamped_and_nan_becomes_none() {
    let high = CreateProgress::new(CreatePhase::Pulling, Some(1.7));
    assert_eq!(high.fraction, Some(1.0));
    let low = CreateProgress::new(CreatePhase::Pulling, Some(-1.0));
    assert_eq!(low.fraction, Some(0.0));
    let middle = CreateProgress::new(CreatePhase::Pulling, Some(0.4));
    assert_eq!(middle.fraction, Some(0.4));
    let nan = CreateProgress::new(CreatePhase::Pulling, Some(f64::NAN));
    assert_eq!(nan.fraction, None);
    let none = CreateProgress::new(CreatePhase::Pulling, None);
    assert_eq!(none.fraction, None);
}

#[test]
fn firewall_check_refuses_a_network_note_or_any_non_loopback_published_port() {
    assert!(network_protected(None, None));
    assert!(!network_protected(Some("started without network"), None));

    let mut loopback = HashMap::new();
    loopback.insert(
        "3211/tcp".to_string(),
        Some(vec![PortBinding {
            host_ip: Some("127.0.0.1".into()),
            host_port: Some("3211".into()),
        }]),
    );
    assert!(network_protected(None, Some(&loopback)));

    let empty = PortMap::new();
    assert!(network_protected(None, Some(&empty)));

    let exposed_only = HashMap::from([("3211/tcp".to_string(), None)]);
    assert!(network_protected(None, Some(&exposed_only)));

    let mut open = HashMap::new();
    open.insert(
        "3211/tcp".to_string(),
        Some(vec![PortBinding {
            host_ip: Some("0.0.0.0".into()),
            host_port: Some("3211".into()),
        }]),
    );
    assert!(!network_protected(None, Some(&open)));

    let mut missing_ip = HashMap::new();
    missing_ip.insert(
        "3211/tcp".to_string(),
        Some(vec![PortBinding {
            host_ip: None,
            host_port: Some("3211".into()),
        }]),
    );
    assert!(!network_protected(None, Some(&missing_ip)));
}
