// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! Plain terminal lines without print macros.

/// Write one formatted line to standard output.
#[macro_export]
macro_rules! term_out {
    () => {{
        use std::io::Write;
        let mut out = std::io::stdout();
        let _ = out.write_all(b"\n");
    }};
    ($($arg:tt)*) => {{
        use std::io::Write;
        let mut out = std::io::stdout();
        let _ = out.write_fmt(format_args!($($arg)*));
        let _ = out.write_all(b"\n");
    }};
}

/// Write one formatted line to standard error.
#[macro_export]
macro_rules! term_err {
    () => {{
        use std::io::Write;
        let mut err = std::io::stderr();
        let _ = err.write_all(b"\n");
    }};
    ($($arg:tt)*) => {{
        use std::io::Write;
        let mut err = std::io::stderr();
        let _ = err.write_fmt(format_args!($($arg)*));
        let _ = err.write_all(b"\n");
    }};
}

/// Write formatted text to standard error without a newline.
#[macro_export]
macro_rules! term_err_write {
    () => {{}};
    ($($arg:tt)*) => {{
        use std::io::Write;
        let mut err = std::io::stderr();
        let _ = err.write_fmt(format_args!($($arg)*));
        let _ = err.flush();
    }};
}
