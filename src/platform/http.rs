use std::ffi::c_void;
use windows::core::{w, HSTRING};
use windows::Win32::Networking::WinHttp::{
    WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest, WinHttpQueryDataAvailable,
    WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest,
    WinHttpSetTimeouts, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_FLAG_SECURE,
    WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_STATUS_CODE,
};

/// Performs a lightweight synchronous HTTPS GET returning raw bytes (zero OpenSSL/tokio bloat).
/// The status code is not checked: callers that parse error bodies keep working.
pub fn https_get_bytes(
    host: &str,
    path: &str,
    extra_headers: Option<&str>,
    max_bytes: usize,
) -> Result<Vec<u8>, String> {
    https_get_with_status(host, path, extra_headers, max_bytes).map(|(_, body)| body)
}

/// Like [`https_get_bytes`] but also returns the final HTTP status code (after redirects,
/// which WinHTTP follows by default). 0 means the server sent no readable status.
pub fn https_get_with_status(
    host: &str,
    path: &str,
    extra_headers: Option<&str>,
    max_bytes: usize,
) -> Result<(u32, Vec<u8>), String> {
    unsafe {
        let session = WinHttpOpen(
            w!("BetterTaskbar/1.0"),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            None,
            None,
            0,
        );
        if session.is_null() {
            return Err("WinHttpOpen failed".into());
        }
        let _ = WinHttpSetTimeouts(session, 5000, 5000, 10000, 30000);

        let host_h = HSTRING::from(host);
        let conn = WinHttpConnect(session, &host_h, 443, 0);
        if conn.is_null() {
            let _ = WinHttpCloseHandle(session);
            return Err("WinHttpConnect failed".into());
        }

        let path_h = HSTRING::from(path);
        let req = WinHttpOpenRequest(
            conn,
            w!("GET"),
            &path_h,
            None,
            None,
            std::ptr::null(),
            WINHTTP_FLAG_SECURE,
        );
        if req.is_null() {
            let _ = WinHttpCloseHandle(conn);
            let _ = WinHttpCloseHandle(session);
            return Err("WinHttpOpenRequest failed".into());
        }

        let headers_opt = extra_headers.map(HSTRING::from);
        let headers_slice = headers_opt.as_ref().map(|h| h.as_wide());
        let send_ok = WinHttpSendRequest(req, headers_slice, None, 0, 0, 0);
        if send_ok.is_err() || WinHttpReceiveResponse(req, std::ptr::null_mut()).is_err() {
            let _ = WinHttpCloseHandle(req);
            let _ = WinHttpCloseHandle(conn);
            let _ = WinHttpCloseHandle(session);
            return Err("WinHttpSendRequest/ReceiveResponse failed".into());
        }

        let mut status = 0u32;
        let mut status_len = std::mem::size_of::<u32>() as u32;
        let _ = WinHttpQueryHeaders(
            req,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            windows::core::PCWSTR::null(),
            Some(&mut status as *mut u32 as *mut c_void),
            &mut status_len,
            std::ptr::null_mut(),
        );

        let mut body = Vec::with_capacity(4096);
        loop {
            let mut avail = 0u32;
            if WinHttpQueryDataAvailable(req, &mut avail).is_err() || avail == 0 {
                break;
            }
            let mut chunk = vec![0u8; avail as usize];
            let mut read = 0u32;
            if WinHttpReadData(req, chunk.as_mut_ptr() as *mut c_void, avail, &mut read).is_err()
                || read == 0
            {
                break;
            }
            body.extend_from_slice(&chunk[..read as usize]);
            if body.len() > max_bytes {
                let _ = WinHttpCloseHandle(req);
                let _ = WinHttpCloseHandle(conn);
                let _ = WinHttpCloseHandle(session);
                return Err("Download exceeded size budget".into());
            }
        }

        let _ = WinHttpCloseHandle(req);
        let _ = WinHttpCloseHandle(conn);
        let _ = WinHttpCloseHandle(session);
        Ok((status, body))
    }
}

/// Performs a lightweight synchronous HTTPS GET returning UTF-8 text.
pub fn https_get(host: &str, path: &str, extra_headers: Option<&str>) -> Result<String, String> {
    let body = https_get_bytes(host, path, extra_headers, 2 * 1024 * 1024)?;
    String::from_utf8(body).map_err(|e| format!("UTF-8 decode error: {e}"))
}

/// Downloads raw bytes from an explicit `https://host/path...` URL (up to 64 MB).
/// Anything but a 2xx answer is an error, so an error page is never mistaken for the file.
pub fn https_download_url_bytes(url: &str) -> Result<Vec<u8>, String> {
    let stripped = url
        .trim()
        .strip_prefix("https://")
        .ok_or_else(|| "Only https:// URLs are supported".to_string())?;
    let (host, rest) = match stripped.find('/') {
        Some(idx) => (&stripped[..idx], &stripped[idx..]),
        None => (stripped, "/"),
    };
    match https_get_with_status(host, rest, None, 64 * 1024 * 1024)? {
        (200..=299, body) => Ok(body),
        (code, _) => Err(format!("Download failed (HTTP {code})")),
    }
}
