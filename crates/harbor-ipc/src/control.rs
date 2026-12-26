use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use tokio::sync::watch;

/// Cloneable control gate shared between the Harbor desktop UI and [`crate::IpcServer`].
///
/// Supports toggling CLI access on/off via an atomic master switch and
/// immediately aborting all live IPC client connections via a monotonic
/// kill-switch generation counter.
#[derive(Clone, Debug)]
pub struct CliControlGate {
    enabled: Arc<AtomicBool>,
    active_clients: Arc<AtomicUsize>,
    kill_tx: watch::Sender<u64>,
}

impl CliControlGate {
    /// Create a new gate with the given initial enabled state.
    pub fn new(initial_enabled: bool) -> Self {
        let (kill_tx, _kill_rx) = watch::channel(0u64);
        Self {
            enabled: Arc::new(AtomicBool::new(initial_enabled)),
            active_clients: Arc::new(AtomicUsize::new(0)),
            kill_tx,
        }
    }

    /// Return whether CLI IPC requests are currently permitted.
    pub fn is_enabled(&self) -> bool {
        self.enabled.load(Ordering::Acquire)
    }

    /// Enable or disable CLI IPC access.
    ///
    /// Disabling (`enabled == false`) has the exact same immediate revocation
    /// guarantee as [`Self::trigger_kill_switch`]: it increments the revocation
    /// generation so all active connections and in-flight handlers terminate
    /// promptly and subsequent requests are rejected with `permission_denied`.
    pub fn set_enabled(&self, enabled: bool) {
        if enabled {
            self.enabled.store(true, Ordering::Release);
        } else {
            let _ = self.trigger_kill_switch();
        }
    }

    /// One-click kill switch ("一键熔断"): disables CLI access and increments
    /// the kill generation unconditionally so every active IPC client task
    /// aborts immediately.
    ///
    /// Returns the new kill-switch generation.
    pub fn trigger_kill_switch(&self) -> u64 {
        self.enabled.store(false, Ordering::Release);
        self.kill_tx.send_modify(|generation| {
            *generation = generation.saturating_add(1);
        });
        *self.kill_tx.borrow()
    }

    /// Current kill-switch generation counter.
    pub fn kill_generation(&self) -> u64 {
        *self.kill_tx.borrow()
    }

    /// Number of active connected IPC clients.
    pub fn active_client_count(&self) -> usize {
        self.active_clients.load(Ordering::Acquire)
    }

    /// Subscribe to kill-switch generation notifications.
    pub fn subscribe_kill(&self) -> watch::Receiver<u64> {
        self.kill_tx.subscribe()
    }

    pub(crate) fn register_client(&self) -> ActiveClientGuard {
        self.active_clients.fetch_add(1, Ordering::AcqRel);
        ActiveClientGuard {
            active_clients: Arc::clone(&self.active_clients),
        }
    }
}

impl Default for CliControlGate {
    fn default() -> Self {
        Self::new(true)
    }
}

pub(crate) struct ActiveClientGuard {
    active_clients: Arc<AtomicUsize>,
}

impl Drop for ActiveClientGuard {
    fn drop(&mut self) {
        self.active_clients.fetch_sub(1, Ordering::AcqRel);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toggle_and_kill_switch_update_state() {
        let gate = CliControlGate::new(true);
        let mut rx = gate.subscribe_kill();

        assert!(gate.is_enabled());
        assert_eq!(gate.kill_generation(), 0);
        assert_eq!(gate.active_client_count(), 0);

        gate.set_enabled(false);
        assert!(!gate.is_enabled());
        assert_eq!(gate.kill_generation(), 1);
        assert!(rx.has_changed().unwrap());
        assert_eq!(*rx.borrow_and_update(), 1);

        gate.set_enabled(true);
        assert!(gate.is_enabled());
        assert_eq!(gate.kill_generation(), 1);

        let new_gen = gate.trigger_kill_switch();
        assert_eq!(new_gen, 2);
        assert!(!gate.is_enabled());
        assert!(rx.has_changed().unwrap());
        assert_eq!(*rx.borrow_and_update(), 2);

        // Triggering again while already disabled still bumps the generation.
        let third_gen = gate.trigger_kill_switch();
        assert_eq!(third_gen, 3);
        assert!(!gate.is_enabled());
        assert!(rx.has_changed().unwrap());
        assert_eq!(*rx.borrow_and_update(), 3);

        // Calling set_enabled(false) while already disabled also bumps unconditionally.
        gate.set_enabled(false);
        assert_eq!(gate.kill_generation(), 4);
        assert!(!gate.is_enabled());
        assert!(rx.has_changed().unwrap());
        assert_eq!(*rx.borrow_and_update(), 4);
    }

    #[test]
    fn active_client_guard_tracks_count() {
        let gate = CliControlGate::new(true);
        let g1 = gate.register_client();
        assert_eq!(gate.active_client_count(), 1);
        let g2 = gate.register_client();
        assert_eq!(gate.active_client_count(), 2);
        drop(g1);
        assert_eq!(gate.active_client_count(), 1);
        drop(g2);
        assert_eq!(gate.active_client_count(), 0);
    }
}
