use crate::dpi::to_wide_null;
use tinycast_core::ai::{redact_secrets, validate_endpoint_url, SseParser};
use windows::core::PCWSTR;
use windows::Win32::Networking::WinHttp::{
    WinHttpAddRequestHeaders, WinHttpCloseHandle, WinHttpConnect, WinHttpOpen,
    WinHttpOpenRequest, WinHttpQueryDataAvailable, WinHttpQueryHeaders, WinHttpReadData,
    WinHttpReceiveResponse, WinHttpSendRequest, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
    WINHTTP_ADDREQ_FLAG_ADD, WINHTTP_FLAG_SECURE, WINHTTP_OPEN_REQUEST_FLAGS,
    WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_STATUS_CODE,
};

struct ParsedUrl {
    https: bool,
    host: String,
    port: u16,
    path: String,
}

fn parse_url(raw: &str) -> Result<ParsedUrl, String> {
    validate_endpoint_url(raw).map_err(|e| e.to_string())?;
    let trimmed = raw.trim();
    let (https, rest) = if let Some(r) = trimmed.strip_prefix("https://") {
        (true, r)
    } else if let Some(r) = trimmed.strip_prefix("http://") {
        (false, r)
    } else {
        return Err("Unsupported URL scheme".into());
    };
    let (host_port, path) = match rest.find('/') {
        Some(idx) => (&rest[..idx], &rest[idx..]),
        None => (rest, "/"),
    };
    let (host, port) = if host_port.starts_with('[') {
        if let Some(end) = host_port.find(']') {
            let h = &host_port[1..end];
            let p = host_port[end + 1..]
                .strip_prefix(':')
                .and_then(|s| s.parse::<u16>().ok())
                .unwrap_or(if https { 443 } else { 80 });
            (h, p)
        } else {
            return Err("Invalid IPv6 host".into());
        }
    } else if let Some((h, p_str)) = host_port.split_once(':') {
        let p = p_str.parse::<u16>().map_err(|_| "Invalid port".to_string())?;
        (h, p)
    } else {
        (host_port, if https { 443 } else { 80 })
    };
    Ok(ParsedUrl {
        https,
        host: host.to_string(),
        port,
        path: path.to_string(),
    })
}

/// Streams an OpenAI-compatible Chat Completions POST request via native WinHTTP (zero TLS bloat).
pub fn stream_chat_completion<F>(
    endpoint_base: &str,
    api_key: Option<&str>,
    model: &str,
    prompt: &str,
    mut on_delta: F,
) -> Result<String, String>
where
    F: FnMut(&str),
{
    let full_url = format!("{}/chat/completions", endpoint_base.trim_end_matches('/'));
    let parsed = parse_url(&full_url)?;
    let body = serde_json::json!({
        "model": model,
        "stream": true,
        "messages": [{"role": "user", "content": prompt}]
    })
    .to_string();

    unsafe {
        let agent = to_wide_null("Tinycast-Win32/1.0");
        let h_session = WinHttpOpen(
            PCWSTR(agent.as_ptr()),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        );
        if h_session.is_null() {
            return Err("WinHttpOpen failed".into());
        }
        let host_w = to_wide_null(&parsed.host);
        let h_conn = WinHttpConnect(h_session, PCWSTR(host_w.as_ptr()), parsed.port, 0);
        if h_conn.is_null() {
            let _ = WinHttpCloseHandle(h_session);
            return Err("WinHttpConnect failed".into());
        }
        let verb = to_wide_null("POST");
        let path_w = to_wide_null(&parsed.path);
        let flags = if parsed.https {
            WINHTTP_FLAG_SECURE
        } else {
            WINHTTP_OPEN_REQUEST_FLAGS(0)
        };
        let h_req = WinHttpOpenRequest(
            h_conn,
            PCWSTR(verb.as_ptr()),
            PCWSTR(path_w.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            std::ptr::null(),
            flags,
        );
        if h_req.is_null() {
            let _ = WinHttpCloseHandle(h_conn);
            let _ = WinHttpCloseHandle(h_session);
            return Err("WinHttpOpenRequest failed".into());
        }

        let mut headers = String::from("Content-Type: application/json\r\n");
        if let Some(key) = api_key.filter(|k| !k.is_empty()) {
            headers.push_str(&format!("Authorization: Bearer {key}\r\n"));
        }
        let headers_w: Vec<u16> = headers.encode_utf16().collect();
        let _ = WinHttpAddRequestHeaders(h_req, &headers_w, WINHTTP_ADDREQ_FLAG_ADD);

        let body_bytes = body.as_bytes();
        let send_ok = WinHttpSendRequest(
            h_req,
            None,
            Some(body_bytes.as_ptr() as *const _),
            body_bytes.len() as u32,
            body_bytes.len() as u32,
            0,
        );
        if send_ok.is_err() || WinHttpReceiveResponse(h_req, std::ptr::null_mut()).is_err() {
            let _ = WinHttpCloseHandle(h_req);
            let _ = WinHttpCloseHandle(h_conn);
            let _ = WinHttpCloseHandle(h_session);
            let msg = format!("Network request failed for {full_url}");
            return Err(if let Some(k) = api_key {
                redact_secrets(&msg, &[k])
            } else {
                msg
            });
        }

        let mut status_code: u32 = 0;
        let mut status_len = std::mem::size_of::<u32>() as u32;
        let _ = WinHttpQueryHeaders(
            h_req,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some(&mut status_code as *mut _ as *mut _),
            &mut status_len,
            std::ptr::null_mut(),
        );

        let mut full_text = String::new();
        let mut raw_err = Vec::new();
        let mut sse = SseParser::default();

        loop {
            let mut avail = 0u32;
            if WinHttpQueryDataAvailable(h_req, &mut avail).is_err() || avail == 0 {
                break;
            }
            let mut buf = vec![0u8; avail as usize];
            let mut read = 0u32;
            if WinHttpReadData(h_req, buf.as_mut_ptr() as *mut _, avail, &mut read).is_err()
                || read == 0
            {
                break;
            }
            let chunk = &buf[..read as usize];
            if status_code != 200 {
                if raw_err.len() < 8000 {
                    raw_err.extend_from_slice(chunk);
                }
                continue;
            }
            for payload in sse.feed(chunk) {
                if payload == "[DONE]" {
                    continue;
                }
                if let Ok(json) = serde_json::from_str::<serde_json::Value>(&payload) {
                    if let Some(delta) = json
                        .pointer("/choices/0/delta/content")
                        .and_then(|v| v.as_str())
                    {
                        full_text.push_str(delta);
                        on_delta(delta);
                    }
                }
            }
        }

        let _ = WinHttpCloseHandle(h_req);
        let _ = WinHttpCloseHandle(h_conn);
        let _ = WinHttpCloseHandle(h_session);

        if status_code != 200 {
            let body_s = String::from_utf8_lossy(&raw_err).to_string();
            let secrets: Vec<&str> = api_key.into_iter().collect();
            return Err(format!(
                "HTTP {status_code}: {}",
                redact_secrets(&body_s, &secrets)
            ));
        }

        Ok(full_text)
    }
}
