//! Shared zero-dependency WinHTTP client with RAII handle cleanup, timeouts, status validation,
//! and strict body size limits.

use std::ffi::c_void;
use std::ptr::{null, null_mut};

use windows::Win32::Foundation::GetLastError;
use windows::Win32::Networking::WinHttp::{
    WINHTTP_ACCESS_TYPE_DEFAULT_PROXY, WINHTTP_ADDREQ_FLAG_ADD, WINHTTP_ADDREQ_FLAG_REPLACE,
    WINHTTP_FLAG_SECURE, WINHTTP_OPEN_REQUEST_FLAGS, WINHTTP_OPTION_REDIRECT_POLICY,
    WINHTTP_OPTION_REDIRECT_POLICY_NEVER, WINHTTP_QUERY_CONTENT_LENGTH, WINHTTP_QUERY_FLAG_NUMBER,
    WINHTTP_QUERY_LOCATION, WINHTTP_QUERY_STATUS_CODE, WinHttpAddRequestHeaders,
    WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest, WinHttpQueryDataAvailable,
    WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest,
    WinHttpSetOption, WinHttpSetTimeouts,
};
use windows::core::{PCWSTR, w};

use super::win32::to_wide_null;

pub const DEFAULT_USER_AGENT: &str = concat!("NotDynamicIsland/", env!("CARGO_PKG_VERSION"));

/// RAII wrapper for any WinHTTP `HINTERNET` handle.
pub struct WinHttpHandleGuard(pub *mut c_void);

impl Drop for WinHttpHandleGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: Exclusively owns this non-null WinHTTP handle.
            unsafe {
                let _ = WinHttpCloseHandle(self.0);
            }
        }
    }
}

pub struct HttpResponse {
    pub status: u32,
    pub location: Option<String>,
    pub body: Vec<u8>,
}

/// Parses an `http://` or `https://` URL into `(is_https, host, port, path)`.
pub fn parse_url(url: &str) -> Option<(bool, String, u16, String)> {
    let trimmed = url.trim();
    let (is_https, rest) = if let Some(r) = trimmed.strip_prefix("https://") {
        (true, r)
    } else {
        (false, trimmed.strip_prefix("http://")?)
    };
    let slash_idx = rest.find('/').unwrap_or(rest.len());
    let authority = &rest[..slash_idx];
    if authority.is_empty() || authority.contains('@') {
        return None;
    }
    let (host, port) = if let Some((h, p_str)) = authority.rsplit_once(':') {
        let port = p_str.parse::<u16>().ok()?;
        (h, port)
    } else {
        (authority, if is_https { 443 } else { 80 })
    };
    if host.is_empty() || host.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return None;
    }
    let path = if slash_idx < rest.len() {
        &rest[slash_idx..]
    } else {
        "/"
    };
    if path.chars().any(|c| c.is_control()) {
        return None;
    }
    Some((is_https, host.to_string(), port, path.to_string()))
}

/// Parses a strictly `https://` URL into `(host, path)` (port 443).
#[cfg(test)]
pub fn parse_https_host_path(url: &str) -> Option<(String, String)> {
    let (is_https, host, port, path) = parse_url(url)?;
    if !is_https || port != 443 {
        return None;
    }
    Some((host, path))
}

fn query_status_code(request: *mut c_void) -> Option<u32> {
    let mut status: u32 = 0;
    let mut len = std::mem::size_of::<u32>() as u32;
    // SAFETY: `status` is valid stack storage matching `len`.
    let res = unsafe {
        WinHttpQueryHeaders(
            request,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some(&mut status as *mut u32 as *mut c_void),
            &mut len,
            null_mut(),
        )
    };
    res.ok().map(|()| status)
}

fn query_content_length(request: *mut c_void) -> Option<u64> {
    let mut size: u32 = 0;
    let mut len = std::mem::size_of::<u32>() as u32;
    // SAFETY: `size` is valid stack storage matching `len`.
    let res = unsafe {
        WinHttpQueryHeaders(
            request,
            WINHTTP_QUERY_CONTENT_LENGTH | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some(&mut size as *mut u32 as *mut c_void),
            &mut len,
            null_mut(),
        )
    };
    res.ok().map(|()| size as u64)
}

fn query_location_header(request: *mut c_void) -> Option<String> {
    let mut byte_len: u32 = 0;
    // SAFETY: Probing required header byte length with `None`.
    let _ = unsafe {
        WinHttpQueryHeaders(
            request,
            WINHTTP_QUERY_LOCATION,
            PCWSTR::null(),
            None,
            &mut byte_len,
            null_mut(),
        )
    };
    if !(2..=16_384).contains(&byte_len) {
        return None;
    }
    let u16_len = (byte_len as usize).div_ceil(2);
    let mut buf = vec![0u16; u16_len];
    let mut actual_bytes = (u16_len * 2) as u32;
    // SAFETY: `buf` is allocated with `actual_bytes` bytes capacity.
    let res = unsafe {
        WinHttpQueryHeaders(
            request,
            WINHTTP_QUERY_LOCATION,
            PCWSTR::null(),
            Some(buf.as_mut_ptr() as *mut c_void),
            &mut actual_bytes,
            null_mut(),
        )
    };
    if res.is_err() {
        return None;
    }
    let valid_u16 = (actual_bytes as usize / 2).min(buf.len());
    let nul_pos = buf[..valid_u16]
        .iter()
        .position(|&c| c == 0)
        .unwrap_or(valid_u16);
    let decoded = String::from_utf16_lossy(&buf[..nul_pos]).trim().to_string();
    if decoded.is_empty() {
        None
    } else {
        Some(decoded)
    }
}

fn build_header_block(headers: &[(&str, &str)]) -> Vec<u16> {
    let mut block = String::new();
    for (k, v) in headers {
        block.push_str(k);
        block.push_str(": ");
        block.push_str(v);
        block.push_str("\r\n");
    }
    block.encode_utf16().collect()
}

/// Core WinHTTP request execution with optional manual redirect handling, progress callback,
/// and streaming early-stop callback.
#[allow(clippy::too_many_arguments)]
pub fn winhttp_request(
    method: &str,
    url: &str,
    user_agent: &str,
    headers: &[(&str, &str)],
    body_payload: Option<&[u8]>,
    timeouts_ms: (i32, i32, i32, i32),
    max_bytes: usize,
    manual_redirects: bool,
    mut on_progress: Option<&mut (dyn FnMut(u64, Option<u64>) + '_)>,
) -> Result<HttpResponse, String> {
    let (is_https, host, port, path) =
        parse_url(url).ok_or_else(|| "Invalid HTTP(S) URL".to_string())?;
    let host_w = to_wide_null(&host);
    let path_w = to_wide_null(&path);
    let ua_w = to_wide_null(user_agent);
    let verb_w = to_wide_null(method);

    // SAFETY: All WinHTTP handles are owned by `WinHttpHandleGuard` and closed on every exit path.
    unsafe {
        let session = WinHttpOpen(
            PCWSTR(ua_w.as_ptr()),
            WINHTTP_ACCESS_TYPE_DEFAULT_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        );
        if session.is_null() {
            return Err("Could not initialize Windows HTTP client".to_string());
        }
        let _session_guard = WinHttpHandleGuard(session);
        let _ = WinHttpSetTimeouts(
            session,
            timeouts_ms.0,
            timeouts_ms.1,
            timeouts_ms.2,
            timeouts_ms.3,
        );

        let connect = WinHttpConnect(session, PCWSTR(host_w.as_ptr()), port, 0);
        if connect.is_null() {
            return Err(format!("Failed to connect to {host}"));
        }
        let _connect_guard = WinHttpHandleGuard(connect);

        let flags = if is_https {
            WINHTTP_FLAG_SECURE
        } else {
            WINHTTP_OPEN_REQUEST_FLAGS(0)
        };
        let request = WinHttpOpenRequest(
            connect,
            PCWSTR(verb_w.as_ptr()),
            PCWSTR(path_w.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            null(),
            flags,
        );
        if request.is_null() {
            return Err("Failed to create HTTP request".to_string());
        }
        let _request_guard = WinHttpHandleGuard(request);

        let _ = WinHttpSetTimeouts(
            request,
            timeouts_ms.0,
            timeouts_ms.1,
            timeouts_ms.2,
            timeouts_ms.3,
        );
        if manual_redirects {
            let policy = WINHTTP_OPTION_REDIRECT_POLICY_NEVER.to_ne_bytes();
            let _ = WinHttpSetOption(
                Some(request as *const c_void),
                WINHTTP_OPTION_REDIRECT_POLICY,
                Some(&policy),
            );
        }

        if !headers.is_empty() {
            let hdr_w = build_header_block(headers);
            if WinHttpAddRequestHeaders(
                request,
                &hdr_w,
                WINHTTP_ADDREQ_FLAG_ADD | WINHTTP_ADDREQ_FLAG_REPLACE,
            )
            .is_err()
            {
                return Err(format!(
                    "WinHttpAddRequestHeaders failed: {:?}",
                    GetLastError()
                ));
            }
        }

        let (payload_ptr, payload_len) = match body_payload {
            Some(bytes) if !bytes.is_empty() => {
                (Some(bytes.as_ptr() as *const c_void), bytes.len() as u32)
            }
            _ => (None, 0),
        };
        if WinHttpSendRequest(request, None, payload_ptr, payload_len, payload_len, 0).is_err() {
            return Err("Network request failed (check internet connection)".to_string());
        }
        if WinHttpReceiveResponse(request, null_mut()).is_err() {
            return Err("No response received from server".to_string());
        }

        let status = query_status_code(request).unwrap_or(0);
        if manual_redirects && matches!(status, 301 | 302 | 303 | 307 | 308) {
            return Ok(HttpResponse {
                status,
                location: query_location_header(request),
                body: Vec::new(),
            });
        }

        let content_length = query_content_length(request);
        if manual_redirects {
            if let Some(cl) = content_length {
                if cl > max_bytes as u64 {
                    return Err(format!("Response size ({cl} bytes) exceeds safety limit"));
                }
            }
        }

        let mut body = match content_length {
            Some(cl) if (cl as usize) <= max_bytes => Vec::with_capacity(cl as usize),
            _ => Vec::new(),
        };

        loop {
            let mut avail = 0u32;
            if WinHttpQueryDataAvailable(request, &mut avail).is_err() || avail == 0 {
                break;
            }
            if body.len() >= max_bytes {
                if manual_redirects {
                    return Err("Response exceeded maximum allowed download size".to_string());
                }
                break;
            }
            let to_read = (avail as usize).min(max_bytes - body.len());
            let mut chunk = vec![0u8; to_read];
            let mut downloaded = 0u32;
            if WinHttpReadData(
                request,
                chunk.as_mut_ptr() as *mut c_void,
                to_read as u32,
                &mut downloaded,
            )
            .is_ok()
                && downloaded > 0
            {
                body.extend_from_slice(&chunk[..downloaded as usize]);
                if let Some(cb) = on_progress.as_deref_mut() {
                    cb(body.len() as u64, content_length);
                }
            } else {
                break;
            }
        }

        Ok(HttpResponse {
            status,
            location: None,
            body,
        })
    }
}

/// Streams a GET response chunk-by-chunk until `on_chunk` returns `true` (early exit) or EOF.
pub fn http_get_stream(
    url: &str,
    user_agent: &str,
    headers: &[(&str, &str)],
    timeouts_ms: (i32, i32, i32, i32),
    max_bytes: usize,
    mut on_chunk: impl FnMut(&[u8]) -> bool,
) -> Result<(), String> {
    let (is_https, host, port, path) =
        parse_url(url).ok_or_else(|| "Invalid HTTP(S) URL".to_string())?;
    let host_w = to_wide_null(&host);
    let path_w = to_wide_null(&path);
    let ua_w = to_wide_null(user_agent);

    // SAFETY: All WinHTTP handles are owned by `WinHttpHandleGuard` and closed on every exit path.
    unsafe {
        let session = WinHttpOpen(
            PCWSTR(ua_w.as_ptr()),
            WINHTTP_ACCESS_TYPE_DEFAULT_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        );
        if session.is_null() {
            return Err("WinHttpOpen failed".to_string());
        }
        let _session_guard = WinHttpHandleGuard(session);
        let _ = WinHttpSetTimeouts(
            session,
            timeouts_ms.0,
            timeouts_ms.1,
            timeouts_ms.2,
            timeouts_ms.3,
        );

        let connect = WinHttpConnect(session, PCWSTR(host_w.as_ptr()), port, 0);
        if connect.is_null() {
            return Err("WinHttpConnect failed".to_string());
        }
        let _connect_guard = WinHttpHandleGuard(connect);

        let flags = if is_https {
            WINHTTP_FLAG_SECURE
        } else {
            WINHTTP_OPEN_REQUEST_FLAGS(0)
        };
        let request = WinHttpOpenRequest(
            connect,
            w!("GET"),
            PCWSTR(path_w.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            null(),
            flags,
        );
        if request.is_null() {
            return Err("WinHttpOpenRequest failed".to_string());
        }
        let _request_guard = WinHttpHandleGuard(request);
        let _ = WinHttpSetTimeouts(
            request,
            timeouts_ms.0,
            timeouts_ms.1,
            timeouts_ms.2,
            timeouts_ms.3,
        );
        if !headers.is_empty() {
            let hdr_w = build_header_block(headers);
            let _ = WinHttpAddRequestHeaders(
                request,
                &hdr_w,
                WINHTTP_ADDREQ_FLAG_ADD | WINHTTP_ADDREQ_FLAG_REPLACE,
            );
        }
        if WinHttpSendRequest(request, None, None, 0, 0, 0).is_err()
            || WinHttpReceiveResponse(request, null_mut()).is_err()
        {
            return Err("HTTP request failed".to_string());
        }
        let status = query_status_code(request).unwrap_or(0);
        if !(200..300).contains(&status) {
            return Err(format!("HTTP {status}"));
        }

        let mut chunk = [0u8; 16 * 1024];
        let mut total_read = 0usize;
        while total_read < max_bytes {
            let to_read = chunk.len().min(max_bytes - total_read) as u32;
            let mut downloaded = 0u32;
            if WinHttpReadData(
                request,
                chunk.as_mut_ptr() as *mut c_void,
                to_read,
                &mut downloaded,
            )
            .is_ok()
                && downloaded > 0
            {
                total_read += downloaded as usize;
                if on_chunk(&chunk[..downloaded as usize]) {
                    break;
                }
            } else {
                break;
            }
        }
        Ok(())
    }
}

/// Performs an HTTP(S) GET request, requiring a 2xx status code and enforcing `max_bytes`.
pub fn http_get_bytes(
    url: &str,
    user_agent: &str,
    headers: &[(&str, &str)],
    max_bytes: usize,
    timeout_ms: i32,
) -> Result<Vec<u8>, String> {
    let resp = winhttp_request(
        "GET",
        url,
        user_agent,
        headers,
        None,
        (timeout_ms, timeout_ms, timeout_ms, timeout_ms),
        max_bytes,
        false,
        None,
    )?;
    if !(200..300).contains(&resp.status) {
        return Err(format!("HTTP {}", resp.status));
    }
    Ok(resp.body)
}

/// Performs an HTTP(S) GET request returning UTF-8 (lossy) text on 2xx status.
pub fn http_get_text(
    url: &str,
    user_agent: &str,
    headers: &[(&str, &str)],
    max_bytes: usize,
    timeout_ms: i32,
) -> Result<String, String> {
    let bytes = http_get_bytes(url, user_agent, headers, max_bytes, timeout_ms)?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

/// Performs an HTTP(S) POST with a JSON body, returning the response body even on 4xx/5xx so
/// callers can inspect structured API errors alongside the HTTP status code.
pub fn http_post_json(
    url: &str,
    user_agent: &str,
    headers: &[(&str, &str)],
    body: &str,
    max_bytes: usize,
    timeouts_ms: (i32, i32, i32, i32),
) -> Result<(u32, String), String> {
    let resp = winhttp_request(
        "POST",
        url,
        user_agent,
        headers,
        Some(body.as_bytes()),
        timeouts_ms,
        max_bytes,
        false,
        None,
    )?;
    Ok((
        resp.status,
        String::from_utf8_lossy(&resp.body).into_owned(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_url_and_https_host_path() {
        assert_eq!(
            parse_url("https://api.github.com/repos/a/b"),
            Some((true, "api.github.com".into(), 443, "/repos/a/b".into()))
        );
        assert_eq!(
            parse_url("http://ip-api.com/json"),
            Some((false, "ip-api.com".into(), 80, "/json".into()))
        );
        assert_eq!(parse_https_host_path("http://example.com/a"), None);
        assert_eq!(parse_https_host_path("https://example.com:8443/a"), None);
        assert_eq!(parse_url("https://user:pass@example.com/a"), None);
    }
}
