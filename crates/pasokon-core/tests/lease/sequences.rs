use pasokon_core::{AgentRef, CallKind, ErrorCode, Lease, Owner, Private};

const BASE: u64 = 10_000;
const STEP_MS: u64 = 10_000;
const TIMEOUT_MS: u64 = 15_000;
const NOTE: &str = "hand back note";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    Take,
    RequestA,
    RequestB,
    Expire,
    HandBackRight,
    HandBackPrev,
    ChangeA,
    ChangeB,
    EndA,
}

const ALL_STEPS: [Step; 9] = [
    Step::Take,
    Step::RequestA,
    Step::RequestB,
    Step::Expire,
    Step::HandBackRight,
    Step::HandBackPrev,
    Step::ChangeA,
    Step::ChangeB,
    Step::EndA,
];

#[derive(Clone)]
struct Model {
    lease: Lease,
    active_a: u32,
    active_b: u32,
}

impl Model {
    fn new() -> Self {
        Self {
            lease: Lease::new(BASE),
            active_a: 0,
            active_b: 0,
        }
    }
}

fn agent_a() -> AgentRef {
    AgentRef {
        id: "A".to_string(),
        label: "Agent A".to_string(),
    }
}

fn agent_b() -> AgentRef {
    AgentRef {
        id: "B".to_string(),
        label: "Agent B".to_string(),
    }
}

#[test]
fn every_five_step_sequence_keeps_the_lease_invariants() {
    let mut total = 0usize;
    let mut path = Vec::with_capacity(5);
    explore(Model::new(), &mut path, &mut total);
    assert_eq!(total, 9usize.pow(5));
}

fn explore(model: Model, path: &mut Vec<Step>, total: &mut usize) {
    if path.len() == 5 {
        *total += 1;
        return;
    }
    for step in ALL_STEPS {
        let mut next = model.clone();
        let now = BASE + (path.len() as u64) * STEP_MS;
        apply_and_check(&mut next, step, now, path);
        path.push(step);
        explore(next, path, total);
        path.pop();
    }
}

fn apply_and_check(model: &mut Model, step: Step, now: u64, path: &[Step]) {
    let before = model.lease.clone();
    let old_epoch = before.epoch();
    let old_owner = before.owner();

    match step {
        Step::Take => {
            let took = model.lease.take(now);
            assert_eq!(
                took,
                old_owner != Owner::Human,
                "path {path:?} step {step:?}"
            );
            if took {
                assert_eq!(model.lease.owner(), Owner::Human);
                assert_eq!(model.lease.request(), before.request());
            } else {
                assert_eq!(model.lease, before, "path {path:?} step {step:?}");
            }
        }
        Step::RequestA | Step::RequestB => {
            let agent = if step == Step::RequestA {
                agent_a()
            } else {
                agent_b()
            };
            let agent_id = agent.id.clone();
            let result = model
                .lease
                .request_human(agent, Private::new("reason"), TIMEOUT_MS, now);
            match old_owner {
                Owner::Agent => {
                    let epoch = result.unwrap();
                    assert_eq!(epoch, old_epoch + 1);
                    assert_eq!(model.lease.owner(), Owner::AgentRequestedHuman);
                    let request = model.lease.request().unwrap();
                    assert_eq!(request.agent.id, agent_id);
                    assert_eq!(request.requested_at, now);
                    assert_eq!(request.expires_at, now + TIMEOUT_MS);
                    assert!(request.waiting);
                }
                Owner::AgentRequestedHuman => {
                    let same_agent = before
                        .request()
                        .is_some_and(|request| request.agent.id == agent_id);
                    if same_agent {
                        assert_eq!(result.unwrap(), old_epoch);
                        assert_eq!(model.lease, before, "path {path:?} step {step:?}");
                    } else {
                        let error = result.unwrap_err();
                        assert_eq!(error.code, ErrorCode::HumanInControl);
                        assert_eq!(model.lease, before, "path {path:?} step {step:?}");
                    }
                }
                Owner::Human => {
                    let error = result.unwrap_err();
                    assert_eq!(error.code, ErrorCode::HumanInControl);
                    assert_eq!(model.lease, before, "path {path:?} step {step:?}");
                }
            }
        }
        Step::Expire => {
            let expired = model.lease.expire(now);
            let due = old_owner != Owner::Agent
                && before
                    .request()
                    .is_some_and(|request| request.waiting && now >= request.expires_at);
            if due {
                assert_eq!(
                    expired,
                    before.request().map(|request| request.agent.clone())
                );
                assert!(!model.lease.request().unwrap().waiting);
                assert_eq!(model.lease.owner(), Owner::Human);
                if old_owner == Owner::Human {
                    assert_eq!(model.lease.epoch(), old_epoch);
                } else {
                    assert_eq!(model.lease.epoch(), old_epoch + 1);
                }
            } else {
                assert_eq!(expired, None, "path {path:?} step {step:?}");
                assert_eq!(model.lease, before, "path {path:?} step {step:?}");
            }
            let after_expire = model.lease.clone();
            let second = model.lease.expire(now);
            assert_eq!(second, None, "path {path:?} step {step:?}");
            assert_eq!(model.lease, after_expire, "path {path:?} step {step:?}");
        }
        Step::HandBackRight => {
            let result = model
                .lease
                .hand_back(old_epoch, Some(Private::new(NOTE)), now);
            if old_owner == Owner::Agent {
                let error = result.unwrap_err();
                assert_eq!(error.code, ErrorCode::StaleLease);
                assert_eq!(model.lease, before, "path {path:?} step {step:?}");
            } else {
                let returned = result.unwrap();
                assert_eq!(returned, before.request().cloned());
                assert_eq!(model.lease.owner(), Owner::Agent);
                assert_eq!(model.lease.epoch(), old_epoch + 1);
                assert_eq!(model.lease.request(), None);
                let expected_for = before.request().map(|request| request.agent.id.clone());
                let stored = model.lease.notes().last().unwrap();
                assert_eq!(stored.for_agent, expected_for);
                assert_eq!(stored.text.expose(), NOTE);
            }
        }
        Step::HandBackPrev => {
            let previous = old_epoch.saturating_sub(1);
            let result = model
                .lease
                .hand_back(previous, Some(Private::new(NOTE)), now);
            let error = result.unwrap_err();
            assert_eq!(error.code, ErrorCode::StaleLease);
            assert_eq!(model.lease, before, "path {path:?} step {step:?}");
        }
        Step::ChangeA | Step::ChangeB => {
            let agent = if step == Step::ChangeA {
                agent_a()
            } else {
                agent_b()
            };
            let agent_id = agent.id.clone();
            let result = model.lease.check_call(agent, CallKind::Change, now);
            match result {
                Ok(epoch) => {
                    assert_eq!(epoch, old_epoch, "path {path:?} step {step:?}");
                    assert_eq!(old_owner, Owner::Agent, "path {path:?} step {step:?}");
                    assert_eq!(model.lease.owner(), Owner::Agent);
                    assert_eq!(
                        model.lease.pen_holder(now),
                        Some(agent_id.as_str()),
                        "path {path:?} step {step:?}"
                    );
                    let seen = model.lease.last_agent().unwrap();
                    assert_eq!(seen.agent.id, agent_id);
                    assert_eq!(seen.at, now);
                    if agent_id == "A" {
                        assert_eq!(model.active_b, 0, "path {path:?} step {step:?}");
                        model.active_a += 1;
                    } else {
                        assert_eq!(model.active_a, 0, "path {path:?} step {step:?}");
                        model.active_b += 1;
                    }
                }
                Err(error) => {
                    assert_eq!(model.lease, before, "path {path:?} step {step:?}");
                    if old_owner != Owner::Agent {
                        assert_eq!(error.code, ErrorCode::HumanInControl);
                    } else {
                        assert_eq!(error.code, ErrorCode::SpaceBusy);
                        assert!(
                            before
                                .pen_holder(now)
                                .is_some_and(|holder| holder != agent_id.as_str()),
                            "path {path:?} step {step:?}"
                        );
                    }
                }
            }
        }
        Step::EndA => {
            let agent_id = agent_a().id;
            model.lease.end_change(&agent_id, old_epoch, now);
            if model.lease.running_changes() < before.running_changes() {
                assert_eq!(model.lease.running_changes() + 1, before.running_changes());
                assert_eq!(
                    model.lease.pen_holder(now),
                    Some(agent_id.as_str()),
                    "path {path:?} step {step:?}"
                );
                model.active_a = model.active_a.saturating_sub(1);
            } else {
                assert_eq!(model.lease, before, "path {path:?} step {step:?}");
            }
        }
    }

    let after = &model.lease;
    if after.owner() != old_owner {
        assert_eq!(after.epoch(), old_epoch + 1, "path {path:?} step {step:?}");
        model.active_a = 0;
        model.active_b = 0;
        assert_eq!(after.pen_holder(now), None, "path {path:?} step {step:?}");
        assert_eq!(after.running_changes(), 0, "path {path:?} step {step:?}");
    } else {
        assert_eq!(after.epoch(), old_epoch, "path {path:?} step {step:?}");
    }
    assert_eq!(
        model.active_a + model.active_b,
        after.running_changes(),
        "path {path:?} step {step:?}"
    );
    assert!(
        !(model.active_a > 0 && model.active_b > 0),
        "path {path:?} step {step:?}"
    );
    if after.running_changes() > 0 {
        let holder = after.pen_holder(now).unwrap();
        if model.active_a > 0 {
            assert_eq!(holder, "A", "path {path:?} step {step:?}");
        }
        if model.active_b > 0 {
            assert_eq!(holder, "B", "path {path:?} step {step:?}");
        }
    }
    if let Some(holder) = after.pen_holder(now) {
        assert!(
            holder == "A" || holder == "B",
            "path {path:?} step {step:?}"
        );
    }
}
