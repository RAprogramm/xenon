// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The poll thread: one background thread owns the snapshot builder and
//! publishes each result as an `Arc<Snapshot>` pointer swap; the UI thread
//! never blocks on IO.

use std::{
    sync::Arc,
    thread::{self, JoinHandle},
    time::Duration
};

use tokio::{
    runtime::{Builder, Runtime},
    sync::mpsc::Sender
};

use crate::snapshot::Snapshot;

/// Spawns the poll thread.
///
/// Every `interval` it runs `builder` on a private current-thread runtime
/// and publishes the resulting snapshot to `tx`. A failing builder publishes
/// nothing and simply retries on the next tick. The thread ends when the
/// receiver is dropped.
#[must_use]
pub fn spawn<E>(
    interval: Duration,
    builder: impl Fn(&mut Runtime) -> Result<Snapshot, E> + Send + 'static,
    tx: Sender<Arc<Snapshot>>
) -> JoinHandle<()> {
    thread::spawn(move || {
        let runtime = Builder::new_current_thread().enable_all().build();
        let Ok(mut runtime) = runtime else {
            return;
        };
        loop {
            if let Ok(snapshot) = builder(&mut runtime)
                && tx.blocking_send(Arc::new(snapshot)).is_err()
            {
                break;
            }
            thread::sleep(interval);
        }
    })
}

#[cfg(test)]
mod tests {
    use std::{
        sync::{
            Arc,
            atomic::{AtomicUsize, Ordering}
        },
        time::Duration
    };

    use tokio::sync::mpsc;
    use xenon::{
        config::Config,
        server::StatusOutput,
        system::machine::{CpuInfo, KernelInfo, MachineInfo, MemoryInfo}
    };

    use super::*;
    use crate::snapshot::{Kpis, MemPlan, Rates, Snapshot};

    const GIB_BYTES: u64 = 1 << 30;

    fn fixture(marker: u64) -> Snapshot {
        Snapshot {
            taken_ms: marker,
            status:   StatusOutput::default(),
            fleet:    vec![],
            machine:  MachineInfo {
                cpu:     CpuInfo {
                    model:   "test".to_string(),
                    threads: 32
                },
                memory:  MemoryInfo {
                    total:     128 * GIB_BYTES,
                    available: 122 * GIB_BYTES,
                    swap:      0
                },
                gpu:     None,
                npu:     None,
                disk:    None,
                kernel:  KernelInfo {
                    release:    "test".to_string(),
                    parameters: vec![]
                },
                runtime: None
            },
            config:   Config::default(),
            kpis:     Kpis::default(),
            mem:      MemPlan::default(),
            updates:  vec![],
            log:      vec![],
            rates:     Rates::default(),
            cpu_clock: None,
            cpu_temp:  None,
            cpu_busy:  None,
            gpu_clock: None,
            theme:     crate::theme::Theme::default()
        }
    }

    #[test]
    fn the_poll_loop_publishes_each_snapshot_in_order_and_stops_on_close() {
        let (tx, mut rx) = mpsc::channel(4);
        let calls = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&calls);
        let handle = spawn(
            Duration::from_millis(5),
            move |_runtime| -> Result<Snapshot, ()> {
                let call = counter.fetch_add(1, Ordering::SeqCst);
                Ok(fixture(call as u64))
            },
            tx
        );

        let first = rx.blocking_recv().expect("the first snapshot arrives");
        let second = rx.blocking_recv().expect("the second snapshot arrives");
        assert_eq!(first.taken_ms, 0);
        assert_eq!(second.taken_ms, 1);

        drop(rx);
        handle.join().expect("the loop stops on channel close");
        assert!(calls.load(Ordering::SeqCst) >= 2);
    }

    #[test]
    fn a_failing_builder_publishes_nothing_and_retries_next_tick() {
        let (tx, mut rx) = mpsc::channel(4);
        let calls = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&calls);
        let handle = spawn(
            Duration::from_millis(5),
            move |_runtime| {
                let call = counter.fetch_add(1, Ordering::SeqCst);
                if call < 2 {
                    Err("not yet")
                } else {
                    Ok(fixture(call as u64))
                }
            },
            tx
        );

        let first = rx
            .blocking_recv()
            .expect("the retrying builder publishes eventually");
        assert_eq!(first.taken_ms, 2);

        drop(rx);
        handle.join().expect("the loop stops on channel close");
    }
}
