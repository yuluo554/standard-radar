//! Optional network fetch (feature `fetch`): ureq + rustls, same request discipline
//! as legacy adapters/base.urlopen_page (UA, timeout, retries on timeout only).

use crate::adapters::base::{
    PageResponse, SourceFailure, MIN_INTERVAL_S, REASON_HTTP, REASON_PARSE, REASON_TIMEOUT,
    RETRIES, TIMEOUT_S, USER_AGENT,
};
use organ_core::json::{self, py_repr_str, JsonValue};
use std::io::Read;
use std::time::{Duration, Instant};

fn once(url: &str) -> Result<PageResponse, SourceFailure> {
    let t0 = Instant::now();
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs_f64(TIMEOUT_S))
        .timeout_read(Duration::from_secs_f64(TIMEOUT_S))
        .timeout_write(Duration::from_secs_f64(TIMEOUT_S))
        .build();
    let resp = match agent.get(url).set("User-Agent", USER_AGENT).call() {
        Ok(r) => r,
        Err(ureq::Error::Status(code, _)) => {
            return Err(SourceFailure::new(
                REASON_HTTP,
                format!("HTTP {}: {}", code, url),
            ));
        }
        Err(ureq::Error::Transport(t)) => {
            return Err(SourceFailure::new(
                REASON_TIMEOUT,
                format!("URLError({}) ({})", py_repr_str(&t.to_string()), url),
            ));
        }
    };
    let status = resp.status() as i64;
    let mut raw: Vec<u8> = Vec::new();
    resp.into_reader().read_to_end(&mut raw).map_err(|e| {
        SourceFailure::new(
            REASON_TIMEOUT,
            format!("URLError({}) ({})", py_repr_str(&e.to_string()), url),
        )
    })?;
    let duration = t0.elapsed().as_secs_f64();
    if status != 200 {
        return Err(SourceFailure::new(
            REASON_HTTP,
            format!("HTTP {}: {}", status, url),
        ));
    }
    let duration_s = (duration * 1000.0).round() / 1000.0;
    let body = match std::str::from_utf8(&raw) {
        Ok(t) => t,
        Err(e) => {
            return Err(SourceFailure::new(
                REASON_PARSE,
                format!(
                    "UnicodeDecodeError({}) ({})",
                    py_repr_str(&format!("utf-8: {}", e)),
                    url
                ),
            ))
        }
    };
    let data = match json::parse(body) {
        Ok(d) => d,
        Err(e) => {
            return Err(SourceFailure::new(
                REASON_PARSE,
                format!("JSONDecodeError({}) ({})", py_repr_str(&e.to_string()), url),
            ))
        }
    };
    match data.get("rows") {
        Some(JsonValue::Array(_)) => {}
        _ => {
            return Err(SourceFailure::new(
                REASON_PARSE,
                format!("KeyError({}) ({})", py_repr_str("rows is not a list"), url),
            ))
        }
    }
    Ok(PageResponse {
        raw,
        status,
        duration_s,
        data: Some(data),
        url: url.to_string(),
    })
}

/// GET 一页 → PageResponse（UA 自标识 / 超时 TIMEOUT_S / 超时重试 RETRIES）。
pub fn urlopen_page(url: &str) -> Result<PageResponse, SourceFailure> {
    let mut last_failure: Option<SourceFailure> = None;
    for attempt in 0..=RETRIES {
        if attempt > 0 {
            let backoff = MIN_INTERVAL_S * (1u32 << attempt) as f64;
            std::thread::sleep(Duration::from_secs_f64(backoff));
        }
        match once(url) {
            Ok(r) => return Ok(r),
            Err(exc) => {
                if exc.reason != REASON_TIMEOUT {
                    return Err(exc);
                }
                last_failure = Some(exc);
            }
        }
    }
    Err(last_failure
        .unwrap_or_else(|| SourceFailure::new(REASON_TIMEOUT, format!("timeout ({})", url))))
}
