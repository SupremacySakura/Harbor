use std::sync::Arc;

use gpui_kit::{App, Global, Task};

/// Stores Harbor's shared multi-threaded Tokio runtime inside GPUI globals.
#[derive(Clone)]
pub struct TokioGlobal(pub Arc<tokio::runtime::Runtime>);

impl Global for TokioGlobal {}

/// Registers the Tokio runtime on the GPUI [`App`].
pub fn init_tokio(cx: &mut App, runtime: Arc<tokio::runtime::Runtime>) {
    cx.set_global(TokioGlobal(runtime));
}

/// Returns a cloneable handle to the shared Tokio runtime.
pub fn tokio_handle(cx: &App) -> tokio::runtime::Handle {
    cx.global::<TokioGlobal>().0.handle().clone()
}

struct AbortOnDrop(tokio::task::AbortHandle);

impl Drop for AbortOnDrop {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// Spawns a Tokio future and returns a GPUI [`Task`] that resolves with its output.
///
/// Dropping the returned [`Task`] aborts the underlying Tokio task immediately.
pub fn spawn_tokio<F, T>(cx: &App, fut: F) -> Task<T>
where
    F: std::future::Future<Output = T> + Send + 'static,
    T: Send + 'static,
{
    let handle = tokio_handle(cx);
    let (tx, rx) = tokio::sync::oneshot::channel();
    let join_handle = handle.spawn(async move {
        let output = fut.await;
        let _ = tx.send(output);
    });
    let abort_guard = AbortOnDrop(join_handle.abort_handle());

    cx.background_executor().spawn(async move {
        let _guard = abort_guard;
        rx.await
            .expect("Tokio task exited before sending result to GPUI bridge")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn abort_on_drop_cancels_tokio_task() {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .enable_time()
            .build()
            .unwrap();
        let (started_tx, started_rx) = tokio::sync::oneshot::channel::<()>();
        let handle = rt.spawn(async move {
            let _ = started_tx.send(());
            tokio::time::sleep(std::time::Duration::from_secs(60)).await;
        });
        let abort_handle = handle.abort_handle();
        let guard = AbortOnDrop(abort_handle);
        rt.block_on(async {
            started_rx.await.unwrap();
        });
        drop(guard);
        let result = rt.block_on(handle);
        assert!(result.is_err());
        assert!(result.unwrap_err().is_cancelled());
    }
}
