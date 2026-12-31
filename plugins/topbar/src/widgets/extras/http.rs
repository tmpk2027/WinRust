//! One small HTTP(S) request with headers and an optional body, over WinINet (the shape
//! `life::fetch` uses, plus what an authenticated API needs). Answers are capped; a
//! non-200 answer is `None`, never dressed up as data. Credentials travel only in the
//! headers the caller built, to the host the caller named.

/// Splits `scheme://host[:port]/path` — the only URL shape the extra widgets accept.
pub(super) fn split_url(url: &str) -> Option<(bool, String, u16, String)> {
    let (https, rest) = match url.split_once("://") {
        Some(("https", r)) => (true, r),
        Some(("http", r)) => (false, r),
        _ => return None,
    };
    let (hostport, path) = match rest.find('/') {
        Some(at) => (&rest[..at], &rest[at..]),
        None => (rest, "/"),
    };
    if hostport.is_empty() || hostport.contains(['@', ' ', '\t']) {
        return None; // no userinfo: a token belongs in a header, not in a URL that gets logged
    }
    let (host, port) = match hostport.rsplit_once(':') {
        Some((h, p)) if !h.is_empty() => (h, p.parse().ok()?),
        _ => (hostport, if https { 443 } else { 80 }),
    };
    Some((https, host.to_string(), port, path.to_string()))
}

/// `method url` with `headers` (one `Name: value` per line, CRLF-terminated by the
/// caller) and `body`; the answer text on HTTP 200, else `None`.
pub(super) fn request(method: &str, url: &str, headers: &str, body: Option<&str>) -> Option<String> {
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::Networking::WinInet::*;
    let (https, host, port, path) = split_url(url)?;
    struct Handle(*mut std::ffi::c_void);
    impl Drop for Handle {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe { InternetCloseHandle(self.0) };
            }
        }
    }
    unsafe {
        let net = Handle(InternetOpenW(crate::wide("WinRust").as_ptr(), INTERNET_OPEN_TYPE_PRECONFIG, null(), null(), 0));
        if net.0.is_null() {
            return None;
        }
        let ms = 10_000u32;
        for opt in [INTERNET_OPTION_CONNECT_TIMEOUT, INTERNET_OPTION_RECEIVE_TIMEOUT] {
            InternetSetOptionW(net.0, opt, &ms as *const u32 as _, 4);
        }
        let conn = Handle(InternetConnectW(net.0, crate::wide(&host).as_ptr(), port, null(), null(), INTERNET_SERVICE_HTTP, 0, 0));
        if conn.0.is_null() {
            return None;
        }
        let flags = INTERNET_FLAG_NO_AUTH | INTERNET_FLAG_NO_COOKIES | INTERNET_FLAG_NO_UI | INTERNET_FLAG_RELOAD
            | INTERNET_FLAG_NO_CACHE_WRITE | if https { INTERNET_FLAG_SECURE } else { 0 };
        let req = Handle(HttpOpenRequestW(conn.0, crate::wide(method).as_ptr(), crate::wide(&path).as_ptr(), null(), null(), null(), flags, 0));
        if req.0.is_null() {
            return None;
        }
        let head = crate::wide(headers);
        let head_len = if headers.is_empty() { 0 } else { (head.len() - 1) as u32 };
        let bytes = body.unwrap_or("").as_bytes();
        let sent = HttpSendRequestW(req.0, if headers.is_empty() { null() } else { head.as_ptr() }, head_len,
            if bytes.is_empty() { null_mut() } else { bytes.as_ptr() as *mut std::ffi::c_void }, bytes.len() as u32);
        if sent == 0 {
            return None;
        }
        let (mut code, mut n) = (0u32, 4u32);
        if HttpQueryInfoW(req.0, HTTP_QUERY_STATUS_CODE | HTTP_QUERY_FLAG_NUMBER, &mut code as *mut u32 as _, &mut n, null_mut()) == 0 || code != 200 {
            return None;
        }
        let (mut out, mut buf) = (Vec::new(), vec![0u8; 16 << 10]);
        loop {
            let mut got = 0u32;
            if InternetReadFile(req.0, buf.as_mut_ptr() as _, buf.len() as u32, &mut got) == 0 {
                return None;
            }
            if got == 0 {
                break;
            }
            out.extend_from_slice(&buf[..got as usize]);
            if out.len() > (256 << 10) {
                return None;
            }
        }
        Some(String::from_utf8_lossy(&out).into_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::split_url;

    #[test]
    fn urls_split_and_userinfo_is_refused() {
        assert_eq!(split_url("https://api.example.com/v1/x?q=1"), Some((true, "api.example.com".into(), 443, "/v1/x?q=1".into())));
        assert_eq!(split_url("http://192.168.1.5:8123/api/states/light.k"), Some((false, "192.168.1.5".into(), 8123, "/api/states/light.k".into())));
        assert_eq!(split_url("https://user:pass@example.com/"), None);
        assert_eq!(split_url("ftp://example.com/"), None);
        assert_eq!(split_url("https:///path"), None);
    }
}
