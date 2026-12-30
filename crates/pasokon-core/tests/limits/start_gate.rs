use super::{id, live};
use pasokon_core::{DockerMemory, ErrorCode, Limits, Power, RESERVE_MB, StartGate};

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

#[test]
fn start_gate_stopped_space_uses_its_own_memory_size() {
    let limits = Limits::default();
    let stopped = [live(1, Power::Stopped, 8192)];
    let mut gate = StartGate::new();
    let some_free = Some(DockerMemory {
        total_mb: 3000,
        used_by_others_mb: 0,
    });
    let error = gate
        .reserve(id(1), &stopped, some_free, &limits)
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::NotEnoughMemory);
    assert!(error.message.contains("8704"));
    assert!(error.message.contains("3000"));

    let large_setting = Limits {
        memory_mb: 8192,
        ..Limits::default()
    };
    let small_stopped = [live(2, Power::Stopped, 1024)];
    let mut reverse_gate = StartGate::new();
    let exact = Some(DockerMemory {
        total_mb: 1024 + RESERVE_MB,
        used_by_others_mb: 0,
    });
    assert_eq!(
        reverse_gate.reserve(id(2), &small_stopped, exact, &large_setting),
        Ok(())
    );
}

#[test]
fn start_gate_second_start_sees_first_stopped_spaces_own_size_reserved() {
    let limits = Limits::default();
    let live = [live(1, Power::Stopped, 4096)];
    let mut gate = StartGate::new();
    let enough = Some(DockerMemory {
        total_mb: 6656,
        used_by_others_mb: 0,
    });
    assert_eq!(gate.reserve(id(1), &live, enough, &limits), Ok(()));
    let short = Some(DockerMemory {
        total_mb: 6655,
        used_by_others_mb: 0,
    });
    let error = gate.reserve(id(2), &live, short, &limits).unwrap_err();
    assert_eq!(error.code, ErrorCode::NotEnoughMemory);
    assert!(error.message.contains("2560"));
    assert!(error.message.contains("2559"));
    assert_eq!(gate.reserve(id(2), &live, enough, &limits), Ok(()));
}

#[test]
fn start_gate_counts_the_larger_size_once_and_keeps_a_paused_start_as_before() {
    let limits = Limits {
        max_running: 5,
        memory_mb: 4096,
        ..Limits::default()
    };
    let docker = Some(DockerMemory {
        total_mb: 8192,
        used_by_others_mb: 0,
    });
    let mut gate = StartGate::new();
    assert_eq!(gate.reserve(id(1), &[], docker, &limits), Ok(()));
    let older = [live(1, Power::Running, 2048)];
    let error = gate.reserve(id(2), &older, docker, &limits).unwrap_err();
    assert_eq!(error.code, ErrorCode::NotEnoughMemory);
    assert!(error.message.contains("4608"));
    assert!(error.message.contains("4096"));
    gate.release(id(1));

    let paused_limits = Limits {
        max_running: 3,
        ..Limits::default()
    };
    let paused = [live(3, Power::Paused, 2048)];
    let no_free = Some(DockerMemory {
        total_mb: 2048,
        used_by_others_mb: 2048,
    });
    let mut paused_gate = StartGate::new();
    assert_eq!(
        paused_gate.reserve(id(3), &paused, no_free, &paused_limits),
        Ok(())
    );
    let needed = paused_limits.memory_mb + RESERVE_MB;
    let short = Some(DockerMemory {
        total_mb: 2048 + needed - 1,
        used_by_others_mb: 0,
    });
    let error = paused_gate
        .reserve(id(4), &paused, short, &paused_limits)
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::NotEnoughMemory);
}
