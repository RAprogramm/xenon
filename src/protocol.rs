// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The stream the protocol owns while the server runs.
//!
//! A client reads the answers over the descriptor it handed the process as
//! standard output. A report line printed on that same descriptor lands in the
//! middle of the protocol and breaks the framing. The server therefore takes
//! the descriptor for the protocol and points the process's standard output at
//! the error stream: every report line, and every child the server spawns with
//! an inherited standard output, then writes where the protocol cannot see it.

use std::{
    fs::File,
    io::{self, Write},
    os::fd::{FromRawFd, OwnedFd},
    pin::Pin,
    task::{Context, Poll}
};

use tokio::{io::AsyncWrite, task::block_in_place};

use crate::error::{AppError, AppResult};

/// The protocol stream: the writer the answers go out on.
///
/// It owns the descriptor, so the client sees the end of the answers when the
/// stream drops and the server stops.
pub struct ProtocolStream {
    descriptor: File
}

impl ProtocolStream {
    /// Take the process's standard output for the protocol.
    ///
    /// The descriptor is duplicated before standard output moves to the error
    /// stream, so the protocol keeps the descriptor the client reads and the
    /// process keeps a standard output that reaches the error stream.
    ///
    /// # Panics
    ///
    /// Writing through the stream panics on a current-thread runtime, where
    /// blocking work has nowhere to run.
    ///
    /// # Errors
    ///
    /// Returns an error when the descriptor cannot be duplicated, or when
    /// standard output cannot be pointed at the error stream.
    pub fn take() -> AppResult<Self> {
        let descriptor = duplicate_standard_output()?;
        point_standard_output_at_error()?;
        Ok(Self {
            descriptor: File::from(descriptor)
        })
    }
}

impl AsyncWrite for ProtocolStream {
    fn poll_write(
        self: Pin<&mut Self>,
        _context: &mut Context<'_>,
        buf: &[u8]
    ) -> Poll<io::Result<usize>> {
        Poll::Ready(block_in_place(|| self.get_mut().descriptor.write(buf)))
    }

    fn poll_flush(self: Pin<&mut Self>, _context: &mut Context<'_>) -> Poll<io::Result<()>> {
        Poll::Ready(Ok(()))
    }

    fn poll_shutdown(self: Pin<&mut Self>, _context: &mut Context<'_>) -> Poll<io::Result<()>> {
        Poll::Ready(Ok(()))
    }
}

/// Duplicate the descriptor standard output writes to.
///
/// The call below is sound because `dup` hands back a new descriptor on the
/// same open file description: the protocol keeps writing to the pipe the
/// client reads, and nothing else in the process holds the new descriptor, so
/// it closes when it drops.
///
/// # Errors
///
/// Returns an error when the duplication fails.
///
/// # Notes
///
/// - SAFETY: `dup` on the fixed standard-output descriptor allocates a new
///   descriptor the process owns; a negative result means the call failed.
/// - SAFETY: `raw` is a fresh descriptor this call allocated and the caller has
///   not used yet, so taking ownership of it is exclusive.
fn duplicate_standard_output() -> AppResult<OwnedFd> {
    let raw = unsafe { libc::dup(libc::STDOUT_FILENO) };
    if raw < 0 {
        return Err(AppError::Generic {
            message: "The server has no standard output to write the answers to. \
                        Run `xenon mcp` again."
                .to_string()
        });
    }
    Ok(unsafe { OwnedFd::from_raw_fd(raw) })
}

/// Point the process's standard output at the error stream.
///
/// The call below is sound because `dup2` makes descriptor 1 refer to the open
/// file description of descriptor 2: everything the process prints afterwards —
/// a report line, a library banner, a child it spawns with an inherited
/// standard output — lands on the error stream and never on the protocol. The
/// protocol holds its own copy of the original descriptor, so the move does not
/// close it.
///
/// # Errors
///
/// Returns an error when the error stream is closed and standard output cannot
/// move onto it.
///
/// # Notes
///
/// - SAFETY: `dup2` makes descriptor 1 refer to the error stream's open file
///   description; the protocol holds its own copy of the original, so the move
///   closes nothing the process still needs.
fn point_standard_output_at_error() -> AppResult<()> {
    let redirected = unsafe { libc::dup2(libc::STDERR_FILENO, libc::STDOUT_FILENO) };
    if redirected != libc::STDOUT_FILENO {
        return Err(AppError::Generic {
            message: "The server cannot move its reports off standard output: the error stream \
                      is closed. Run `xenon mcp` again."
                .to_string()
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::{
        env::{current_exe, var_os},
        io::{Read, Seek, SeekFrom},
        process::{Command, Stdio, exit}
    };

    use tokio::io::AsyncWriteExt;

    use super::*;

    /// The variable that turns a test run into the child of the stream test.
    const CHILD: &str = "XENON_PROTOCOL_STREAM_CHILD";

    /// The name the test harness filters on, which the child runs with
    /// `--exact`.
    const NAME: &str = "protocol::tests::the_reports_stay_off_the_protocol_stream";

    /// One JSON line of the protocol, what the client reads.
    const PROTOCOL_LINE: &str = "{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{}}";

    /// A report line, what the process prints.
    const REPORT_LINE: &str = "a report line the server prints";

    /// The stream writes the bytes it is given, and nothing else.
    #[tokio::test(flavor = "multi_thread")]
    async fn the_stream_writes_what_it_is_given() {
        let file = tempfile::tempfile().expect("the temporary file opens");
        let mut stream = ProtocolStream {
            descriptor: file.try_clone().expect("the descriptor copies")
        };
        stream
            .write_all(format!("{PROTOCOL_LINE}\n").as_bytes())
            .await
            .expect("the stream takes the line");
        stream.flush().await.expect("the stream flushes");
        let mut written = String::new();
        let mut reader = file.try_clone().expect("the descriptor copies");
        reader
            .seek(SeekFrom::Start(0))
            .expect("the read starts at the front");
        reader
            .read_to_string(&mut written)
            .expect("the line reads back");
        assert_eq!(written, format!("{PROTOCOL_LINE}\n"));
    }

    /// A report line never reaches the descriptor the protocol writes to.
    ///
    /// The child takes standard output for the protocol, writes one protocol
    /// line and prints one report line, then ends. The parent reads what the
    /// child left on each descriptor.
    #[tokio::test(flavor = "multi_thread")]
    async fn the_reports_stay_off_the_protocol_stream() {
        if var_os(CHILD).is_none() {
            let output = Command::new(current_exe().expect("the test binary runs"))
                .args(["--exact", NAME, "--nocapture", "--test-threads=1"])
                .env(CHILD, "1")
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .output()
                .expect("the child runs");
            let stdout = String::from_utf8_lossy(&output.stdout);
            let stderr = String::from_utf8_lossy(&output.stderr);
            assert!(
                stdout.ends_with(&format!("{PROTOCOL_LINE}\n")),
                "the protocol is the last thing on the descriptor: {stdout}"
            );
            assert!(
                !stdout.contains(REPORT_LINE),
                "the report line stays off the protocol: {stdout}"
            );
            assert!(
                stderr.contains(REPORT_LINE),
                "the report line reaches the error stream: {stderr}"
            );
            return;
        }
        let mut stream = ProtocolStream::take().expect("the server takes standard output");
        stream
            .write_all(format!("{PROTOCOL_LINE}\n").as_bytes())
            .await
            .expect("the stream takes the line");
        println!("{REPORT_LINE}");
        exit(0);
    }
}
