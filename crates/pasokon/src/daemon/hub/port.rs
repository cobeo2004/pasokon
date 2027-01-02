//! Opening, closing, starting and rechecking a Space's Mac port.

use std::sync::Arc;

use pasokon_core::project::check_port;
use pasokon_core::{CoreError, ErrorCode, Power, SpaceId};

use crate::daemon::log;

use super::port_support::{PortEntry, PortWorkerGuard, admit_open};
use super::remote::is_remote;
use super::state::{Hub, ensure_open};

impl Hub {
    /// The Mac port currently shown open for this Space, if any.
    pub fn host_port(&self, id: SpaceId) -> Option<u16> {
        self.lock().ports.get(&id).map(|entry| entry.port)
    }

    pub async fn open_port(self: &Arc<Self>, id: SpaceId, port: u16) -> Result<(), CoreError> {
        check_port(port)?;
        Self::check_local_space(&self.lock(), id)?;
        let turn = self.port_turn(id);
        let _held = turn.lock().await;
        admit_open(&self.lock(), id)?;
        self.host_ports().check(port).await?;
        let (already, changed) = {
            let mut inner = self.lock();
            admit_open(&inner, id)?;
            let same = inner
                .ports
                .get(&id)
                .is_some_and(|entry| entry.port == port && !entry.closing);
            inner.ports_checked.insert(id);
            if same {
                (true, false)
            } else {
                let previous = inner.ports.get(&id).map(|entry| entry.port);
                inner.ports.insert(
                    id,
                    PortEntry {
                        port,
                        closing: false,
                    },
                );
                (false, previous != Some(port))
            }
        };
        if changed {
            self.bump();
        }
        if already {
            log::port_opened(id);
            return Ok(());
        }
        let result = self.backend_port(id, Some(port)).await;
        let error = match (result, self.open_post_error(id)) {
            (Err(error), _) => Some(error),
            (Ok(()), Some(error)) => Some(error),
            (Ok(()), None) => None,
        };
        if let Some(error) = error {
            self.close_failed_open(id).await;
            return Err(error);
        }
        log::port_opened(id);
        Ok(())
    }

    pub async fn close_port(&self, id: SpaceId) -> Result<(), CoreError> {
        {
            let inner = self.lock();
            Self::check_local_space(&inner, id)?;
            ensure_open(&inner)?;
        }
        let turn = self.port_turn(id);
        let _held = turn.lock().await;
        {
            let mut inner = self.lock();
            Self::check_local_space(&inner, id)?;
            ensure_open(&inner)?;
            if let Some(entry) = inner.ports.get_mut(&id) {
                entry.closing = true;
            } else if inner.ports_checked.contains(&id) {
                return Ok(());
            }
            // Not checked yet: an earlier service may have left a port open.
        }
        match self.backend_port(id, None).await {
            Ok(()) => self.finished_close(id),
            Err(error) if error.code == ErrorCode::SpaceNotFound => self.finished_close(id),
            Err(error) => {
                log::port_close_failed(id);
                Err(error)
            }
        }
    }

    fn finished_close(&self, id: SpaceId) -> Result<(), CoreError> {
        self.lock().ports_checked.insert(id);
        self.remove_entry(id);
        log::port_closed(id);
        Ok(())
    }

    /// Schedules port work after a refresh without delaying the refresh.
    pub(crate) fn after_refresh(&self, listed: bool) {
        let Some(hub) = self.strong() else {
            return;
        };
        let mut inner = self.lock();
        if inner.closing || inner.ports_worker {
            return;
        }
        let mut closing = Vec::new();
        let mut recheck = Vec::new();
        if listed {
            inner.close_ports_of_stopped();
        }
        for (id, entry) in &inner.ports {
            if entry.closing {
                closing.push(*id);
            } else {
                recheck.push((*id, entry.port));
            }
        }
        let mut startup = Vec::new();
        if listed {
            for (id, runtime) in &inner.runtime {
                if !inner.state.spaces.get(id).is_some_and(is_remote)
                    && matches!(runtime.runtime.power, Power::Running | Power::Paused)
                    && !inner.ports_checked.contains(id)
                {
                    startup.push(*id);
                }
            }
            for orphan in &inner.orphans {
                if let Some(id) = SpaceId::from_container_name(&orphan.runtime.name)
                    && matches!(orphan.runtime.power, Power::Running | Power::Paused)
                    && !inner.ports_checked.contains(&id)
                    && !startup.contains(&id)
                {
                    startup.push(id);
                }
            }
        }
        if closing.is_empty() && startup.is_empty() && recheck.is_empty() {
            return;
        }
        inner.ports_worker = true;
        drop(inner);
        let guard = PortWorkerGuard::new(Arc::clone(&hub));
        tokio::spawn(async move {
            let _guard = guard;
            hub.port_worker(closing, startup, recheck).await;
        });
    }

    async fn port_worker(
        &self,
        closing: Vec<SpaceId>,
        startup: Vec<SpaceId>,
        recheck: Vec<(SpaceId, u16)>,
    ) {
        for id in closing {
            self.retry_closing(id).await;
        }
        for id in startup {
            self.startup_close(id).await;
        }
        for (id, port) in recheck {
            self.recheck_one(id, port).await;
        }
    }

    async fn retry_closing(&self, id: SpaceId) {
        let turn = self.port_turn(id);
        let _held = turn.lock().await;
        {
            let inner = self.lock();
            let active = !inner.closing && inner.ports.get(&id).is_some_and(|entry| entry.closing);
            if !active {
                return;
            }
        }
        if self.backend_closed(id).await && self.remove_entry(id) {
            log::port_closed(id);
        }
    }

    async fn startup_close(&self, id: SpaceId) {
        let turn = self.port_turn(id);
        let _held = turn.lock().await;
        {
            let inner = self.lock();
            if inner.closing
                || inner.ops.contains_key(&id)
                || inner.ports_checked.contains(&id)
                || inner.state.spaces.get(&id).is_some_and(is_remote)
            {
                return;
            }
            let attached = inner.runtime.get(&id).map(|runtime| runtime.runtime.power);
            let orphan = inner
                .orphans
                .iter()
                .find(|orphan| SpaceId::from_container_name(&orphan.runtime.name) == Some(id))
                .map(|orphan| orphan.runtime.power);
            if !matches!(attached.or(orphan), Some(Power::Running | Power::Paused)) {
                return;
            }
        }
        if self.backend_port(id, None).await.is_ok() {
            self.lock().ports_checked.insert(id);
        }
    }

    async fn recheck_one(&self, id: SpaceId, port: u16) {
        match self.host_ports().check(port).await {
            Err(error) if error.code == ErrorCode::PortBlocked => {}
            _ => return,
        }
        let turn = self.port_turn(id);
        let _held = turn.lock().await;
        {
            let mut inner = self.lock();
            if inner.closing {
                return;
            }
            match inner.ports.get_mut(&id) {
                Some(entry) if entry.port == port && !entry.closing => entry.closing = true,
                _ => return,
            }
        }
        if self.backend_closed(id).await {
            if self.remove_entry(id) {
                log::port_closed(id);
            }
        } else {
            log::port_close_failed(id);
        }
    }
}
