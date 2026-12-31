//! Active native call counting and waiting until every call settles.

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::task::{Context, Poll};

use super::session::Session;

pub struct ActiveGuard {
    session: Arc<Session>,
}

impl Session {
    pub fn enter_active(self: &Arc<Self>) -> ActiveGuard {
        self.active.fetch_add(1, Ordering::SeqCst);
        ActiveGuard {
            session: Arc::clone(self),
        }
    }
}

impl Drop for ActiveGuard {
    fn drop(&mut self) {
        self.session.active.fetch_sub(1, Ordering::SeqCst);
    }
}

pub struct WaitActive {
    pub session: Arc<Session>,
}
impl Future for WaitActive {
    type Output = ();

    fn poll(self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<Self::Output> {
        if self.session.active() == 0 {
            Poll::Ready(())
        } else {
            Poll::Pending
        }
    }
}
