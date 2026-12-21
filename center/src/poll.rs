// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The poll thread: one background thread owns the snapshot builder and
//! publishes what it returns every tick; the UI thread never blocks on IO.

use std::{
    thread::{self, JoinHandle},
    time::Duration
};

use tokio::{
    runtime::{Builder, Runtime},
    sync::mpsc::Sender
};

/// Spawns the poll thread.
///
/// Every `interval` it runs `builder` on a private current-thread runtime
/// and publishes the value it returned to `tx`, success or failure alike:
/// the payload decides what the app learns. The thread ends when the
/// receiver is dropped.
#[must_use]
pub fn spawn<T: Send + 'static>(
    interval: Duration,
    builder: impl Fn(&mut Runtime) -> T + Send + 'static,
    tx: Sender<T>
) -> JoinHandle<()> {
    thread::spawn(move || {
        let runtime = Builder::new_current_thread().enable_all().build();
        let Ok(mut runtime) = runtime else {
            return;
        };
        loop {
            let event = builder(&mut runtime);
            if tx.blocking_send(event).is_err() {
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

    use super::*;
    use crate::snapshot::{Snapshot, fixture};

    fn marked_fixture(marker: u64) -> Snapshot {
        let mut snapshot = fixture();
        snapshot.taken_ms = marker;
        snapshot
    }

    #[test]
    fn the_poll_loop_publishes_each_snapshot_in_order_and_stops_on_close() {
        let (tx, mut rx) = mpsc::channel(4);
        let calls = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&calls);
        let handle = spawn(
            Duration::from_millis(5),
            move |_runtime| {
                let call = counter.fetch_add(1, Ordering::SeqCst);
                marked_fixture(u64::try_from(call).unwrap_or(u64::MAX))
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
    fn a_failing_tick_publishes_its_error_and_the_loop_continues() {
        let (tx, mut rx) = mpsc::channel(4);
        let calls = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&calls);
        let handle = spawn(
            Duration::from_millis(5),
            move |_runtime| {
                let call = counter.fetch_add(1, Ordering::SeqCst);
                if call < 2 {
                    Err("not yet".to_string())
                } else {
                    Ok(u64::try_from(call).unwrap_or(u64::MAX))
                }
            },
            tx
        );
        let failed = rx.blocking_recv().expect("the failure reaches the app");
        assert_eq!(failed, Err("not yet".to_string()));
        let retried = rx.blocking_recv().expect("the retry reaches the app");
        assert_eq!(retried, Err("not yet".to_string()));
        let third = rx
            .blocking_recv()
            .expect("the success follows the failures");
        assert_eq!(third, Ok(2));
        drop(rx);
        handle.join().expect("the loop stops on channel close");
    }
}
