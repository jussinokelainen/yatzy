use std::fs::OpenOptions;
use std::io::Write;
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

use axum::extract::{ConnectInfo, Request};
use axum::middleware::Next;
use axum::response::Response;
use chrono::Local;
use std::net::SocketAddr;

struct Logger {
    file: Mutex<std::fs::File>,
}

static LOGGER: OnceLock<Logger> = OnceLock::new();

// Opens the log file of this run in the logs directory. Every line that
// gets logged is written to the file and to stdout, like the original
// server did. Like there, a missing logs directory is a panic.
pub fn setup() {
    setup_in("/logs");
}

fn setup_in(directory: &str) {
    let time_now = Local::now().format("%Y-%m-%d_%H-%M-%S").to_string();
    let log_file_name = format!("{}/{}.log", directory, time_now);
    let file = OpenOptions::new()
        .create(true)
        .write(true)
        .append(true)
        .open(&log_file_name)
        .unwrap_or_else(|err| panic!("could not open log file {}: {}", log_file_name, err));

    let _ = LOGGER.set(Logger {
        file: Mutex::new(file),
    });
}

// Writes a single line to stdout and the log file
pub fn raw(line: &str) {
    println!("{}", line);

    if let Some(logger) = LOGGER.get() {
        if let Ok(mut file) = logger.file.lock() {
            let _ = writeln!(file, "{}", line);
        }
    }
}

// Print helper functions matching the original server
#[allow(dead_code)]
pub fn ok(msg: &str) {
    tagged("\x1b[32m OK \x1b[0m", msg)
}

pub fn info(msg: &str) {
    tagged("\x1b[35m INFO \x1b[0m", msg)
}

pub fn errout(msg: &str) {
    tagged("\x1b[31m ERROR \x1b[0m", msg)
}

fn tagged(tag: &str, msg: &str) {
    raw(&format!(
        "{} [{}] {}",
        Local::now().format("%Y/%m/%d %H:%M:%S"),
        tag,
        msg
    ));
}

// Middleware that writes one line per request to the log, in the
// same style the original server used
pub async fn log_request(request: Request, next: Next) -> Response {
    let start = Instant::now();
    let method = request.method().clone();
    let path = request.uri().path().to_string();
    let ip = client_ip(&request);

    let response = next.run(request).await;

    let status = response.status().as_u16();
    raw(&format!(
        "[LOG] {} | {} | {:>27} | {:>40} | {} \"{}\"",
        Local::now().format("%Y/%m/%d %H:%M:%S"),
        colored_status(status),
        format!("\x1b[90m\x1b[47m {:?} \x1b[0m", start.elapsed()),
        ip,
        colored_method(&method.to_string()),
        path
    ));

    response
}

// The address the request came from, preferring what a proxy in front
// of the server reports, like the original server did
fn client_ip(request: &Request) -> String {
    for name in ["x-forwarded-for", "x-real-ip"] {
        if let Some(value) = request.headers().get(name).and_then(|v| v.to_str().ok()) {
            let first = value.split(',').next().unwrap_or("").trim();
            if !first.is_empty() {
                return first.to_string();
            }
        }
    }

    if let Some(connect_info) = request.extensions().get::<ConnectInfo<SocketAddr>>() {
        return connect_info.0.ip().to_string();
    }

    "unknown".to_string()
}

fn colored_method(method: &str) -> String {
    let color = match method {
        "GET" => "\x1b[44m\x1b[97m",
        "POST" => "\x1b[46m\x1b[97m",
        _ => "\x1b[33m\x1b[97m",
    };

    format!("{} {:>4} \x1b[0m", color, method)
}

fn colored_status(status: u16) -> String {
    let color = match status {
        200..=299 => "\x1b[42m\x1b[97m",
        300..=399 => "\x1b[47m\x1b[90m",
        400..=499 => "\x1b[43m\x1b[97m",
        _ => "\x1b[41m\x1b[97m",
    };

    format!("{} {:>3} \x1b[0m", color, status)
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use std::net::{IpAddr, Ipv4Addr};

    fn request(headers: &[(&str, &str)]) -> Request {
        let mut builder = Request::builder().uri("/");
        for (name, value) in headers {
            builder = builder.header(*name, *value);
        }
        builder.body(Body::empty()).unwrap()
    }

    fn with_connect_info(mut request: Request, ip: [u8; 4], port: u16) -> Request {
        request.extensions_mut().insert(ConnectInfo(SocketAddr::new(
            IpAddr::V4(Ipv4Addr::from(ip)),
            port,
        )));
        request
    }

    #[test]
    fn client_ip_prefers_forwarded_for() {
        let request = request(&[
            ("x-forwarded-for", "1.2.3.4, 5.6.7.8"),
            ("x-real-ip", "9.9.9.9"),
        ]);
        assert_eq!(client_ip(&request), "1.2.3.4");
    }

    #[test]
    fn client_ip_falls_back_to_real_ip() {
        let request = request(&[("x-real-ip", "9.9.9.9")]);
        assert_eq!(client_ip(&request), "9.9.9.9");
    }

    #[test]
    fn client_ip_falls_back_to_the_connection_address() {
        let request = with_connect_info(request(&[]), [127, 0, 0, 1], 1234);
        assert_eq!(client_ip(&request), "127.0.0.1");
    }

    #[test]
    fn client_ip_is_unknown_without_any_address() {
        assert_eq!(client_ip(&request(&[])), "unknown");
    }

    #[test]
    fn empty_forwarded_values_are_ignored() {
        let request = with_connect_info(
            request(&[("x-forwarded-for", " , "), ("x-real-ip", "")]),
            [10, 0, 0, 2],
            1,
        );
        assert_eq!(client_ip(&request), "10.0.0.2");
    }

    #[test]
    fn log_format_helpers_keep_the_status_and_method_visible() {
        for status in [200u16, 301, 404, 500] {
            assert!(colored_status(status).contains(&status.to_string()));
        }

        for method in ["GET", "POST", "DELETE"] {
            assert!(colored_method(method).contains(method));
        }
    }

    #[test]
    fn tagged_lines_are_written_without_a_log_file() {
        // LOGGER is not set in tests, raw still writes to stdout and must not panic
        raw("test log line");
        ok("ok line");
        info("info line");
        errout("error line");
    }

    #[test]
    fn setup_writes_log_lines_to_a_file() {
        let directory = std::env::temp_dir().join(format!("yatzy-log-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&directory);
        std::fs::create_dir_all(&directory).unwrap();

        setup_in(directory.to_str().unwrap());
        raw("hello from the logging test");
        info("tagged info from the logging test");

        let contents: String = std::fs::read_dir(&directory)
            .unwrap()
            .map(|entry| std::fs::read_to_string(entry.unwrap().path()).unwrap())
            .collect();

        assert!(contents.contains("hello from the logging test"));
        assert!(contents.contains("tagged info from the logging test"));

        let _ = std::fs::remove_dir_all(&directory);
    }

    #[test]
    #[should_panic(expected = "could not open log file")]
    fn setup_panics_when_the_log_directory_is_missing() {
        setup_in("/this/directory/does/not/exist");
    }
}
