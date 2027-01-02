//! Test hook to shorten the project setup and server time limits.

use super::ProjectTiming;

pub fn set_test_limits(limits: ProjectTiming) {
    super::timing::set(limits);
}
