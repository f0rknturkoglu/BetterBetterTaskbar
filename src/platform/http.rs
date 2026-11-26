use std::ffi::c_void;
use windows::core::{w, HSTRING};
use windows::Win32::Networking::WinHttp::{
    WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest, WinHttpQueryDataAvailable,
    WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest, WinHttpSetTimeouts,
    WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_FLAG_SECURE,
};

/// Performs a lightweight synchronous HTTPS GET using native WinHTTP (zero OpenSSL/tokio bloat).
pub fn https_get(host: &str, path: &str, extra_headers: Option<&str>) -> Result<String, String> {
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
        let _ = WinHttpSetTimeouts(session, 4000, 4000, 4000, 6000);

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
            if body.len() > 2 * 1024 * 1024 {
                break;
            }
        }

        let _ = WinHttpCloseHandle(req);
        let _ = WinHttpCloseHandle(conn);
        let _ = WinHttpCloseHandle(session);

        String::from_utf8(body).map_err(|e| format!("UTF-8 decode error: {e}"))
    }
}
