use super::assert_validate_error;
use pasokon_core::Limits;

#[test]
fn limits_defaults_match_the_contract_and_validate() {
    let limits = Limits::default();
    assert_eq!(limits.max_running, 3);
    assert_eq!(limits.memory_mb, 2048);
    assert_eq!(limits.idle_suspend_minutes, 30);
    assert_eq!(limits.takeover_timeout_s, 900);
    assert_eq!(limits.human_wait_s, 10);
    assert_eq!(limits.max_file_bytes, 10_485_760);
    assert_eq!(limits.sync_max_bytes, 104_857_600);
    assert_eq!(limits.sync_max_files, 5_000);
    assert_eq!(limits.validate(), Ok(()));
}

#[test]
fn limits_validate_max_running_at_both_ends_and_one_past() {
    let mut limits = Limits {
        max_running: 1,
        ..Limits::default()
    };
    assert_eq!(limits.validate(), Ok(()));
    limits.max_running = 10;
    assert_eq!(limits.validate(), Ok(()));
    limits.max_running = 0;
    assert_validate_error(&limits, "max_running", "1", "10");
    limits.max_running = 11;
    assert_validate_error(&limits, "max_running", "1", "10");
}

#[test]
fn limits_validate_memory_mb_at_both_ends_and_one_past() {
    let mut limits = Limits {
        memory_mb: 1024,
        ..Limits::default()
    };
    assert_eq!(limits.validate(), Ok(()));
    limits.memory_mb = 16_384;
    assert_eq!(limits.validate(), Ok(()));
    limits.memory_mb = 1023;
    assert_validate_error(&limits, "memory_mb", "1024", "16384");
    limits.memory_mb = 16_385;
    assert_validate_error(&limits, "memory_mb", "1024", "16384");
}

#[test]
fn limits_validate_idle_suspend_minutes_at_both_ends_and_one_past() {
    let mut limits = Limits {
        idle_suspend_minutes: 1,
        ..Limits::default()
    };
    assert_eq!(limits.validate(), Ok(()));
    limits.idle_suspend_minutes = 1440;
    assert_eq!(limits.validate(), Ok(()));
    limits.idle_suspend_minutes = 0;
    assert_validate_error(&limits, "idle_suspend_minutes", "1", "1440");
    limits.idle_suspend_minutes = 1441;
    assert_validate_error(&limits, "idle_suspend_minutes", "1", "1440");
}

#[test]
fn limits_validate_takeover_timeout_s_at_both_ends_and_one_past() {
    let mut limits = Limits {
        takeover_timeout_s: 1,
        ..Limits::default()
    };
    assert_eq!(limits.validate(), Ok(()));
    limits.takeover_timeout_s = 3600;
    assert_eq!(limits.validate(), Ok(()));
    limits.takeover_timeout_s = 0;
    assert_validate_error(&limits, "takeover_timeout_s", "1", "3600");
    limits.takeover_timeout_s = 3601;
    assert_validate_error(&limits, "takeover_timeout_s", "1", "3600");
}

#[test]
fn limits_validate_human_wait_s_at_both_ends_and_one_past() {
    let mut limits = Limits {
        human_wait_s: 0,
        ..Limits::default()
    };
    assert_eq!(limits.validate(), Ok(()));
    limits.human_wait_s = 60;
    assert_eq!(limits.validate(), Ok(()));
    limits.human_wait_s = 61;
    assert_validate_error(&limits, "human_wait_s", "0", "60");
}

#[test]
fn limits_validate_max_file_bytes_at_both_ends_and_one_past() {
    let mut limits = Limits {
        max_file_bytes: 1,
        ..Limits::default()
    };
    assert_eq!(limits.validate(), Ok(()));
    limits.max_file_bytes = 104_857_600;
    assert_eq!(limits.validate(), Ok(()));
    limits.max_file_bytes = 0;
    assert_validate_error(&limits, "max_file_bytes", "1", "104857600");
    limits.max_file_bytes = 104_857_601;
    assert_validate_error(&limits, "max_file_bytes", "1", "104857600");
}

#[test]
fn limits_validate_sync_max_bytes_at_both_ends_and_one_past() {
    let mut limits = Limits {
        sync_max_bytes: 1_048_576,
        ..Limits::default()
    };
    assert_eq!(limits.validate(), Ok(()));
    limits.sync_max_bytes = 1_073_741_824;
    assert_eq!(limits.validate(), Ok(()));
    limits.sync_max_bytes = 1_048_575;
    assert_validate_error(&limits, "sync_max_bytes", "1048576", "1073741824");
    limits.sync_max_bytes = 1_073_741_825;
    assert_validate_error(&limits, "sync_max_bytes", "1048576", "1073741824");
}

#[test]
fn limits_validate_sync_max_files_at_both_ends_and_one_past() {
    let mut limits = Limits {
        sync_max_files: 1,
        ..Limits::default()
    };
    assert_eq!(limits.validate(), Ok(()));
    limits.sync_max_files = 50_000;
    assert_eq!(limits.validate(), Ok(()));
    limits.sync_max_files = 0;
    assert_validate_error(&limits, "sync_max_files", "1", "50000");
    limits.sync_max_files = 50_001;
    assert_validate_error(&limits, "sync_max_files", "1", "50000");
}
