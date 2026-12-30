//! A per-test-thread limit on how many pasokon daemons run at once.

use std::sync::{Condvar, Mutex};
use std::thread::ThreadId;

pub struct SlotGuard {
    owner: ThreadId,
}

impl Drop for SlotGuard {
    fn drop(&mut self) {
        let (lock, ready) = &SLOTS;
        let mut held = match lock.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        if let Some(index) = held.iter().position(|(id, _)| *id == self.owner) {
            held[index].1 = held[index].1.saturating_sub(1);
            if held[index].1 == 0 {
                held.remove(index);
            }
            ready.notify_all();
        }
    }
}

pub fn acquire_slot() -> SlotGuard {
    let owner = std::thread::current().id();
    let (lock, ready) = &SLOTS;
    let mut held = match lock.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    };
    loop {
        if let Some(entry) = held.iter_mut().find(|(id, _)| *id == owner) {
            entry.1 += 1;
            return SlotGuard { owner };
        }
        if held.len() < MAX_ACTIVE_TESTS {
            held.push((owner, 1));
            return SlotGuard { owner };
        }
        held = match ready.wait(held) {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
    }
}

const MAX_ACTIVE_TESTS: usize = 2;
static SLOTS: (Mutex<Vec<(ThreadId, usize)>>, Condvar) = (Mutex::new(Vec::new()), Condvar::new());
