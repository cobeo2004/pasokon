use pasokon_core::{
    DockerMemory, ErrorCode, Limits, LiveSpace, Power, RESERVE_MB, SpaceId, StartGate,
    check_file_size,
};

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

#[test]
fn limits_defaults_match_the_contract_and_validate() {
    let limits = Limits::default();
    assert_eq!(limits.max_running, 3);
    assert_eq!(limits.memory_mb, 2048);
    assert_eq!(limits.idle_suspend_minutes, 30);
    assert_eq!(limits.takeover_timeout_s, 900);
    assert_eq!(limits.human_wait_s, 10);
    assert_eq!(limits.max_file_bytes, 10_485_760);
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
fn check_file_size_allows_exactly_the_maximum_and_rejects_one_more() {
    let limits = Limits::default();
    assert_eq!(check_file_size(0, &limits), Ok(()));
    assert_eq!(check_file_size(limits.max_file_bytes, &limits), Ok(()));
    let error = check_file_size(limits.max_file_bytes + 1, &limits).unwrap_err();
    assert_eq!(error.code, ErrorCode::FileTooLarge);

    let small = Limits {
        max_file_bytes: 1,
        ..Limits::default()
    };
    assert_eq!(check_file_size(1, &small), Ok(()));
    assert_eq!(
        check_file_size(2, &small).unwrap_err().code,
        ErrorCode::FileTooLarge
    );
}

#[test]
fn start_gate_refuses_two_starts_for_the_last_place_and_release_frees_it() {
    let limits = Limits::default();
    let live = [live(1, Power::Running, 2048), live(2, Power::Running, 2048)];
    let mut gate = StartGate::new();
    assert_eq!(gate.reserve(id(3), &live, None, &limits), Ok(()));
    let error = gate.reserve(id(4), &live, None, &limits).unwrap_err();
    assert_eq!(error.code, ErrorCode::SpaceLimitReached);
    assert!(error.message.contains("3"));
    gate.release(id(3));
    assert_eq!(gate.reserve(id(4), &live, None, &limits), Ok(()));
    gate.release(id(4));
    gate.release(id(999));
}

#[test]
fn start_gate_counts_each_running_and_reserved_id_once() {
    let limits = Limits::default();
    let running = [
        live(1, Power::Running, 2048),
        live(1, Power::Running, 2048),
        live(2, Power::Running, 2048),
    ];
    let mut gate = StartGate::new();
    assert_eq!(gate.reserve(id(3), &running, None, &limits), Ok(()));
    let error = gate.reserve(id(4), &running, None, &limits).unwrap_err();
    assert_eq!(error.code, ErrorCode::SpaceLimitReached);

    let mut overlap = StartGate::new();
    assert_eq!(
        overlap.reserve(id(1), &[live(2, Power::Running, 2048)], None, &limits),
        Ok(())
    );
    assert_eq!(
        overlap.reserve(
            id(3),
            &[live(1, Power::Running, 2048), live(2, Power::Running, 2048)],
            None,
            &limits
        ),
        Ok(())
    );
    let error = overlap
        .reserve(
            id(4),
            &[live(1, Power::Running, 2048), live(2, Power::Running, 2048)],
            None,
            &limits,
        )
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::SpaceLimitReached);
}

#[test]
fn start_gate_rejects_the_same_id_twice_and_releases_unknown_ids() {
    let limits = Limits::default();
    let mut gate = StartGate::new();
    assert_eq!(gate.reserve(id(1), &[], None, &limits), Ok(()));
    let error = gate.reserve(id(1), &[], None, &limits).unwrap_err();
    assert_eq!(error.code, ErrorCode::SpaceBusy);
    gate.release(id(2));
    gate.release(id(1));
    assert_eq!(gate.reserve(id(1), &[], None, &limits), Ok(()));
}

#[test]
fn start_gate_rejects_a_running_id_as_invalid_input_before_limits() {
    let limits = Limits {
        max_running: 1,
        ..Limits::default()
    };
    let live = [live(1, Power::Running, 2048)];
    let mut gate = StartGate::new();
    let error = gate.reserve(id(1), &live, None, &limits).unwrap_err();
    assert_eq!(error.code, ErrorCode::InvalidInput);
    assert!(error.message.contains("already running"));
    let error = gate.reserve(id(2), &live, None, &limits).unwrap_err();
    assert_eq!(error.code, ErrorCode::SpaceLimitReached);
}

#[test]
fn start_gate_reports_busy_before_invalid_input_and_limit_before_memory() {
    let limits = Limits {
        max_running: 1,
        ..Limits::default()
    };
    let mut gate = StartGate::new();
    assert_eq!(gate.reserve(id(1), &[], None, &limits), Ok(()));
    let busies = gate
        .reserve(id(1), &[live(1, Power::Running, 2048)], None, &limits)
        .unwrap_err();
    assert_eq!(busies.code, ErrorCode::SpaceBusy);

    let tiny = Some(DockerMemory {
        total_mb: 0,
        used_by_others_mb: 0,
    });
    let limit = gate.reserve(id(2), &[], tiny, &limits).unwrap_err();
    assert_eq!(limit.code, ErrorCode::SpaceLimitReached);
    assert!(limit.message.contains("1"));
}

#[test]
fn start_gate_paused_space_counts_for_memory_but_not_for_running() {
    let limits = Limits {
        max_running: 2,
        ..Limits::default()
    };
    let muted = [live(1, Power::Running, 2048), live(2, Power::Paused, 2048)];
    let needed = limits.memory_mb + RESERVE_MB;
    let exactly_paused_short = Some(DockerMemory {
        total_mb: 2048 + 2048 + needed - 1,
        used_by_others_mb: 0,
    });
    let mut gate = StartGate::new();
    let error = gate
        .reserve(id(3), &muted, exactly_paused_short, &limits)
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::NotEnoughMemory);
    assert!(error.message.contains(&needed.to_string()));
    assert!(error.message.contains(&(needed - 1).to_string()));

    let enough = Some(DockerMemory {
        total_mb: 2048 + 2048 + needed,
        used_by_others_mb: 0,
    });
    assert_eq!(gate.reserve(id(3), &muted, enough, &limits), Ok(()));
    let error = gate.reserve(id(4), &muted, enough, &limits).unwrap_err();
    assert_eq!(error.code, ErrorCode::SpaceLimitReached);
}

#[test]
fn start_gate_resuming_a_paused_space_needs_no_new_memory() {
    let limits = Limits {
        max_running: 1,
        ..Limits::default()
    };
    let live = [live(1, Power::Paused, 2048)];
    let no_free = Some(DockerMemory {
        total_mb: 2048,
        used_by_others_mb: 2048,
    });
    let mut gate = StartGate::new();
    assert_eq!(gate.reserve(id(1), &live, no_free, &limits), Ok(()));
    let error = gate.reserve(id(2), &live, no_free, &limits).unwrap_err();
    assert_eq!(error.code, ErrorCode::SpaceLimitReached);
    gate.release(id(2));

    let memory_limits = Limits::default();
    let needed = memory_limits.memory_mb + RESERVE_MB;
    let mut memory_gate = StartGate::new();
    assert_eq!(
        memory_gate.reserve(id(1), &live, no_free, &memory_limits),
        Ok(())
    );
    assert_eq!(
        memory_gate.reserve(
            id(2),
            &[],
            Some(DockerMemory {
                total_mb: needed + memory_limits.memory_mb - 1,
                used_by_others_mb: 0,
            }),
            &memory_limits
        ),
        Ok(())
    );
}

#[test]
fn start_gate_passes_with_exactly_enough_memory_and_fails_one_mb_less() {
    let limits = Limits::default();
    let needed = limits.memory_mb + RESERVE_MB;
    let mut gate = StartGate::new();
    let exact = Some(DockerMemory {
        total_mb: 10_000,
        used_by_others_mb: 10_000 - needed,
    });
    assert_eq!(gate.reserve(id(1), &[], exact, &limits), Ok(()));
    gate.release(id(1));
    let short = Some(DockerMemory {
        total_mb: 10_000,
        used_by_others_mb: 10_000 - needed + 1,
    });
    let error = gate.reserve(id(1), &[], short, &limits).unwrap_err();
    assert_eq!(error.code, ErrorCode::NotEnoughMemory);
    assert!(error.message.contains(&needed.to_string()));
    assert!(error.message.contains(&(needed - 1).to_string()));
    assert!(error.message.contains("MB"));
}

#[test]
fn start_gate_memory_counts_our_spaces_and_reserved_unlive_starts() {
    let limits = Limits {
        max_running: 10,
        ..Limits::default()
    };
    let needed = limits.memory_mb + RESERVE_MB;
    let live = [
        live(1, Power::Running, 2048),
        live(2, Power::Paused, 2048),
        live(3, Power::Stopped, 999),
    ];
    let mut gate = StartGate::new();
    let docker = Some(DockerMemory {
        total_mb: 10_000,
        used_by_others_mb: 1_000,
    });
    assert_eq!(gate.reserve(id(4), &live, docker, &limits), Ok(()));
    assert_eq!(gate.reserve(id(5), &live, docker, &limits), Ok(()));
    let error = gate.reserve(id(6), &live, docker, &limits).unwrap_err();
    assert_eq!(error.code, ErrorCode::NotEnoughMemory);
    assert!(error.message.contains(&needed.to_string()));
}

#[test]
fn start_gate_does_not_count_a_reserved_id_twice_when_it_becomes_live() {
    let limits = Limits::default();
    let needed = limits.memory_mb + RESERVE_MB;
    let mut gate = StartGate::new();
    assert_eq!(gate.reserve(id(1), &[], None, &limits), Ok(()));
    let live = [live(1, Power::Running, 2048)];
    let total = 1_000 + 2048 + needed;
    let docker = Some(DockerMemory {
        total_mb: total,
        used_by_others_mb: 1_000,
    });
    assert_eq!(gate.reserve(id(2), &live, docker, &limits), Ok(()));
}

#[test]
fn start_gate_without_docker_numbers_skips_the_memory_check_but_still_reserves() {
    let limits = Limits::default();
    let needed = limits.memory_mb + RESERVE_MB;
    let mut gate = StartGate::new();
    assert_eq!(gate.reserve(id(1), &[], None, &limits), Ok(()));
    let short = Some(DockerMemory {
        total_mb: limits.memory_mb + needed - 1,
        used_by_others_mb: 0,
    });
    let error = gate.reserve(id(2), &[], short, &limits).unwrap_err();
    assert_eq!(error.code, ErrorCode::NotEnoughMemory);
    let enough = Some(DockerMemory {
        total_mb: limits.memory_mb + needed,
        used_by_others_mb: 0,
    });
    assert_eq!(gate.reserve(id(2), &[], enough, &limits), Ok(()));
}

#[test]
fn start_gate_memory_arithmetic_saturates() {
    let limits = Limits::default();
    let live = [live(1, Power::Running, u64::MAX)];
    let mut gate = StartGate::new();
    let docker = Some(DockerMemory {
        total_mb: 1_000,
        used_by_others_mb: 50_000,
    });
    let error = gate.reserve(id(2), &live, docker, &limits).unwrap_err();
    assert_eq!(error.code, ErrorCode::NotEnoughMemory);
    assert!(error.message.contains("0 MB"));
}
