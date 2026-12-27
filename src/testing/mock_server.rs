// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The tiny HTTP server the test modules point their clients at.
//!
//! One responder answers every route: the test module hands it the request
//! route and body, and it returns the status and payload the wire carries.
//! The port is ephemeral, so tests never collide, and the server lives for
//! the process.

use std::{
    io::{BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    thread
};

/// A mock HTTP server answering on an ephemeral port.
pub struct MockServer {
    /// The port the server answers on.
    pub port: u16
}

impl MockServer {
    /// Start the server: every connection goes to the responder, which
    /// turns the request route and body into the answer payload, and the
    /// answer carries a 200 status.
    ///
    /// # Panics
    ///
    /// Panics when no free port can be bound, which the test machine does
    /// not do.
    #[must_use]
    pub fn start(responder: impl Fn(&str, &[u8]) -> Vec<u8> + Send + Sync + 'static) -> Self {
        Self::start_status(move |route, body| (200, responder(route, body)))
    }

    /// Start the server whose answers carry a status of their own: the
    /// responder picks the status and the payload, so a test can answer a
    /// refusal the way the server writes one.
    ///
    /// # Panics
    ///
    /// Panics when no free port can be bound, which the test machine does
    /// not do.
    #[must_use]
    pub fn start_status(
        responder: impl Fn(&str, &[u8]) -> (u16, Vec<u8>) + Send + Sync + 'static
    ) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a free port for the mock");
        let port = listener.local_addr().expect("the bound address").port();
        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                answer(stream, &responder);
            }
        });
        Self {
            port
        }
    }
}

/// One answer of the mock: the status and the payload the wire carries.
type Answer = (u16, Vec<u8>);

/// The responder every request of the mock runs through.
type Responder<'a> = dyn Fn(&str, &[u8]) -> Answer + Send + Sync + 'a;

/// The reason phrase that stands for a status on the wire.
const fn reason(status: u16) -> &'static str {
    match status {
        200 => "OK",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        422 => "Unprocessable Entity",
        429 => "Too Many Requests",
        500 => "Internal Server Error",
        503 => "Service Unavailable",
        _ => "Status"
    }
}

/// Read one request and write the responder's status and payload back.
fn answer(mut stream: TcpStream, responder: &Responder<'_>) {
    let mut reader = BufReader::new(&mut stream);
    let mut request_line = String::new();
    if reader.read_line(&mut request_line).is_err() {
        return;
    }
    let mut content_length = 0_usize;
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).is_err() {
            return;
        }
        if line == "\r\n" || line.is_empty() {
            break;
        }
        if let Some(length) = line
            .to_ascii_lowercase()
            .strip_prefix("content-length:")
            .and_then(|value| value.trim().parse().ok())
        {
            content_length = length;
        }
    }
    let mut body = vec![0_u8; content_length];
    let _ = reader.read_exact(&mut body);
    let route = request_line.split_whitespace().nth(1).unwrap_or_default();
    let (status, payload) = responder(route, &body);
    let head = format!(
        "HTTP/1.1 {status} {phrase}\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n",
        phrase = reason(status),
        length = payload.len()
    );
    let _ = stream.write_all(head.as_bytes());
    let _ = stream.write_all(&payload);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_mock_server_answers_the_responder_payload() {
        let server = MockServer::start(|route, _body| format!("answered {route}").into_bytes());
        let mut stream =
            std::net::TcpStream::connect(("127.0.0.1", server.port)).expect("the mock listens");
        stream
            .write_all(b"GET /v1/mock HTTP/1.1\r\nHost: x\r\n\r\n")
            .expect("the request lands");
        let mut text = String::new();
        stream
            .read_to_string(&mut text)
            .expect("the answer arrives");
        assert!(text.contains("answered /v1/mock"), "{text}");
        assert!(text.starts_with("HTTP/1.1 200 OK"), "{text}");
    }

    #[test]
    fn the_mock_server_answers_the_status_the_responder_picks() {
        let server = MockServer::start_status(|_, _| (404, b"no such route".to_vec()));
        let mut stream =
            std::net::TcpStream::connect(("127.0.0.1", server.port)).expect("the mock listens");
        stream
            .write_all(b"GET /v1/mock HTTP/1.1\r\nHost: x\r\n\r\n")
            .expect("the request lands");
        let mut text = String::new();
        stream
            .read_to_string(&mut text)
            .expect("the answer arrives");
        assert!(text.starts_with("HTTP/1.1 404"), "{text}");
        assert!(text.contains("no such route"), "{text}");
    }
}
