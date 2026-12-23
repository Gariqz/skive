use serde::de::DeserializeOwned;
use serde_json::Value;
use std::time::Duration;

pub const DEFAULT_USER_AGENT: &str = "Skive/0.4.0";
pub const DEFAULT_MAX_BODY_BYTES: usize = 2 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedUrl {
    pub scheme: String,
    pub host: String,
    pub port: u16,
    pub has_explicit_port: bool,
    pub path_and_query: String,
}

impl ParsedUrl {
    pub fn parse(raw: &str) -> Result<Self, String> {
        let trimmed = raw.trim();
        let (raw_scheme, rest) = trimmed
            .split_once("://")
            .ok_or_else(|| "URL missing scheme separator".to_string())?;
        let scheme = raw_scheme.to_ascii_lowercase();
        if scheme != "http" && scheme != "https" {
            return Err(format!("Unsupported URL scheme: {scheme}"));
        }

        let default_port = if scheme == "https" { 443 } else { 80 };
        let without_fragment = rest.split('#').next().unwrap_or(rest);

        let authority_end = without_fragment
            .find(['/', '?'])
            .unwrap_or(without_fragment.len());
        let raw_authority = &without_fragment[..authority_end];
        let tail = &without_fragment[authority_end..];

        // Strip optional userinfo (`user:pass@host`).
        let authority = match raw_authority.rsplit_once('@') {
            Some((_, after)) => after,
            None => raw_authority,
        };
        if authority.is_empty() {
            return Err("URL missing host".to_string());
        }

        let (host, port, has_explicit_port) = if let Some(after_bracket) = authority.strip_prefix('[')
        {
            let (ipv6, after_close) = after_bracket
                .split_once(']')
                .ok_or_else(|| "Malformed IPv6 host literal".to_string())?;
            if ipv6.is_empty() {
                return Err("Empty IPv6 host literal".to_string());
            }
            if after_close.is_empty() {
                (ipv6.to_string(), default_port, false)
            } else if let Some(port_str) = after_close.strip_prefix(':') {
                let p = port_str
                    .parse::<u16>()
                    .map_err(|_| format!("Invalid port: {port_str}"))?;
                if p == 0 {
                    return Err("Port 0 is invalid".to_string());
                }
                (ipv6.to_string(), p, true)
            } else {
                return Err(format!("Malformed authority suffix: {after_close}"));
            }
        } else if let Some((h, port_str)) = authority.rsplit_once(':') {
            if h.is_empty() {
                return Err("URL missing host".to_string());
            }
            if h.contains(':') {
                return Err("Unbracketed IPv6 literal in URL".to_string());
            }
            let p = port_str
                .parse::<u16>()
                .map_err(|_| format!("Invalid port: {port_str}"))?;
            if p == 0 {
                return Err("Port 0 is invalid".to_string());
            }
            (h.to_string(), p, true)
        } else {
            (authority.to_string(), default_port, false)
        };

        let path_and_query = if tail.is_empty() {
            "/".to_string()
        } else if tail.starts_with('?') {
            format!("/{tail}")
        } else {
            tail.to_string()
        };

        Ok(Self {
            scheme,
            host,
            port,
            has_explicit_port,
            path_and_query,
        })
    }

    pub fn is_loopback(&self) -> bool {
        is_loopback_host(&self.host)
    }

    pub fn host_display(&self) -> String {
        if self.has_explicit_port {
            if self.host.contains(':') {
                format!("[{}]:{}", self.host, self.port)
            } else {
                format!("{}:{}", self.host, self.port)
            }
        } else if self.host.contains(':') {
            format!("[{}]", self.host)
        } else {
            self.host.clone()
        }
    }

    pub fn query(&self) -> Option<&str> {
        self.path_and_query.split_once('?').map(|(_, q)| q)
    }
}

pub fn is_loopback_host(host: &str) -> bool {
    let clean = host
        .trim()
        .trim_start_matches('[')
        .trim_end_matches(']');
    clean == "127.0.0.1" || clean == "::1" || clean.eq_ignore_ascii_case("localhost")
}

pub fn url_encode(s: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(s.len());
    for &b in s.as_bytes() {
        let unreserved = b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~');
        if unreserved {
            out.push(b as char);
        } else {
            out.push('%');
            out.push(HEX[(b >> 4) as usize] as char);
            out.push(HEX[(b & 0x0F) as usize] as char);
        }
    }
    out
}

pub fn url_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b'%' if i + 2 < bytes.len() => {
                if let (Some(hi), Some(lo)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2])) {
                    out.push((hi << 4) | lo);
                    i += 3;
                } else {
                    out.push(b'%');
                    i += 1;
                }
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

pub fn parse_query_params(query: &str) -> Vec<(String, String)> {
    let trimmed = query.strip_prefix('?').unwrap_or(query);
    if trimmed.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    for pair in trimmed.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (k, v) = match pair.split_once('=') {
            Some((k, v)) => (url_decode(k), url_decode(v)),
            None => (url_decode(pair), String::new()),
        };
        out.push((k, v));
    }
    out
}

pub fn encode_form_urlencoded(params: &[(&str, &str)]) -> String {
    let mut out = String::new();
    for (i, (k, v)) in params.iter().enumerate() {
        if i > 0 {
            out.push('&');
        }
        out.push_str(&url_encode(k));
        out.push('=');
        out.push_str(&url_encode(v));
    }
    out
}

pub fn build_url_with_params(base: &str, params: &[(&str, &str)]) -> String {
    if params.is_empty() {
        return base.to_string();
    }
    let sep = if base.contains('?') { '&' } else { '?' };
    format!("{base}{sep}{}", encode_form_urlencoded(params))
}

#[derive(Debug, Clone)]
pub struct HttpResponse {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl HttpResponse {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }

    pub fn text_lossy(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }

    pub fn json<T: DeserializeOwned>(&self) -> Result<T, String> {
        serde_json::from_slice(&self.body).map_err(|e| format!("invalid JSON: {e}"))
    }
}

#[derive(Debug, Clone)]
pub enum HttpError {
    InvalidUrl(String),
    Transport(String),
    Timeout(String),
}

impl std::fmt::Display for HttpError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidUrl(m) => write!(f, "invalid URL: {m}"),
            Self::Transport(m) => write!(f, "{m}"),
            Self::Timeout(m) => write!(f, "timeout: {m}"),
        }
    }
}

#[derive(Debug, Clone)]
pub struct HttpRequest {
    pub method: &'static str,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: Option<Vec<u8>>,
    pub connect_timeout: Duration,
    pub read_timeout: Duration,
    pub write_timeout: Duration,
    pub max_body_bytes: usize,
    pub allow_loopback_self_signed: bool,
}

impl HttpRequest {
    pub fn get(url: impl Into<String>) -> Self {
        Self::new("GET", url)
    }

    pub fn post(url: impl Into<String>) -> Self {
        Self::new("POST", url)
    }

    fn new(method: &'static str, url: impl Into<String>) -> Self {
        Self {
            method,
            url: url.into(),
            headers: Vec::new(),
            body: None,
            connect_timeout: Duration::from_secs(6),
            read_timeout: Duration::from_secs(10),
            write_timeout: Duration::from_secs(6),
            max_body_bytes: DEFAULT_MAX_BODY_BYTES,
            allow_loopback_self_signed: false,
        }
    }

    pub fn header(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.headers.push((name.into(), value.into()));
        self
    }

    pub fn timeout(mut self, timeout: Duration) -> Self {
        self.connect_timeout = timeout;
        self.read_timeout = timeout;
        self.write_timeout = timeout;
        self
    }

    pub fn connect_timeout(mut self, timeout: Duration) -> Self {
        self.connect_timeout = timeout;
        self
    }

    pub fn read_timeout(mut self, timeout: Duration) -> Self {
        self.read_timeout = timeout;
        self
    }

    pub fn write_timeout(mut self, timeout: Duration) -> Self {
        self.write_timeout = timeout;
        self
    }

    pub fn max_body_bytes(mut self, max: usize) -> Self {
        self.max_body_bytes = max;
        self
    }

    pub fn body_bytes(mut self, bytes: Vec<u8>) -> Self {
        self.body = Some(bytes);
        self
    }

    pub fn body_string(self, body: impl Into<String>) -> Self {
        self.body_bytes(body.into().into_bytes())
    }

    pub fn json_body(mut self, val: &Value) -> Result<Self, String> {
        let bytes = serde_json::to_vec(val).map_err(|e| format!("serialize JSON body: {e}"))?;
        if !self
            .headers
            .iter()
            .any(|(k, _)| k.eq_ignore_ascii_case("content-type"))
        {
            self.headers
                .push(("Content-Type".to_string(), "application/json".to_string()));
        }
        self.body = Some(bytes);
        Ok(self)
    }

    pub fn form_body(mut self, params: &[(&str, &str)]) -> Self {
        let encoded = encode_form_urlencoded(params);
        if !self
            .headers
            .iter()
            .any(|(k, _)| k.eq_ignore_ascii_case("content-type"))
        {
            self.headers.push((
                "Content-Type".to_string(),
                "application/x-www-form-urlencoded".to_string(),
            ));
        }
        self.body = Some(encoded.into_bytes());
        self
    }

    pub fn allow_loopback_self_signed(mut self, allow: bool) -> Self {
        self.allow_loopback_self_signed = allow;
        self
    }

    fn effective_user_agent(&self) -> &str {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case("user-agent"))
            .map(|(_, v)| v.as_str())
            .unwrap_or(DEFAULT_USER_AGENT)
    }

    pub fn send(self) -> Result<HttpResponse, HttpError> {
        let parsed = ParsedUrl::parse(&self.url).map_err(HttpError::InvalidUrl)?;
        let trust_loopback_cert =
            self.allow_loopback_self_signed && parsed.scheme == "https" && parsed.is_loopback();
        platform::execute(self, parsed, trust_loopback_cert)
    }
}

#[cfg(target_os = "windows")]
mod platform {
    use super::{HttpError, HttpRequest, HttpResponse, ParsedUrl};
    use std::ffi::c_void;
    use std::sync::OnceLock;
    use windows::core::{s, w};
    use windows::Win32::Foundation::GetLastError;
    use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};

    const WINHTTP_ACCESS_TYPE_DEFAULT_PROXY: u32 = 0;
    const WINHTTP_ACCESS_TYPE_NO_PROXY: u32 = 1;
    const WINHTTP_ACCESS_TYPE_NAMED_PROXY: u32 = 3;
    const WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY: u32 = 4;

    const WINHTTP_FLAG_SECURE: u32 = 0x0080_0000;
    const WINHTTP_ADDREQ_FLAG_ADD: u32 = 0x2000_0000;
    const WINHTTP_ADDREQ_FLAG_REPLACE: u32 = 0x8000_0000;

    const WINHTTP_QUERY_STATUS_CODE: u32 = 19;
    const WINHTTP_QUERY_RAW_HEADERS_CRLF: u32 = 22;
    const WINHTTP_QUERY_FLAG_NUMBER: u32 = 0x2000_0000;

    const WINHTTP_OPTION_SECURITY_FLAGS: u32 = 31;
    const WINHTTP_OPTION_DECOMPRESSION: u32 = 118;
    const WINHTTP_DECOMPRESSION_FLAG_ALL: u32 = 0x0000_0003;

    const SECURITY_FLAG_IGNORE_UNKNOWN_CA: u32 = 0x0000_0100;
    const SECURITY_FLAG_IGNORE_CERT_WRONG_USAGE: u32 = 0x0000_0200;
    const SECURITY_FLAG_IGNORE_CERT_CN_INVALID: u32 = 0x0000_1000;
    const SECURITY_FLAG_IGNORE_CERT_DATE_INVALID: u32 = 0x0000_2000;

    const ERROR_INSUFFICIENT_BUFFER: u32 = 122;
    const ERROR_WINHTTP_TIMEOUT: u32 = 12002;

    type HInternet = *mut c_void;

    struct WinHttpApi {
        open: unsafe extern "system" fn(*const u16, u32, *const u16, *const u16, u32) -> HInternet,
        close_handle: unsafe extern "system" fn(HInternet) -> i32,
        set_timeouts: unsafe extern "system" fn(HInternet, i32, i32, i32, i32) -> i32,
        connect: unsafe extern "system" fn(HInternet, *const u16, u16, u32) -> HInternet,
        open_request: unsafe extern "system" fn(
            HInternet,
            *const u16,
            *const u16,
            *const u16,
            *const u16,
            *const *const u16,
            u32,
        ) -> HInternet,
        add_request_headers: unsafe extern "system" fn(HInternet, *const u16, u32, u32) -> i32,
        set_option: unsafe extern "system" fn(HInternet, u32, *const c_void, u32) -> i32,
        send_request:
            unsafe extern "system" fn(HInternet, *const u16, u32, *const c_void, u32, u32, usize) -> i32,
        receive_response: unsafe extern "system" fn(HInternet, *mut c_void) -> i32,
        query_headers:
            unsafe extern "system" fn(HInternet, u32, *const u16, *mut c_void, *mut u32, *mut u32) -> i32,
        read_data: unsafe extern "system" fn(HInternet, *mut c_void, u32, *mut u32) -> i32,
    }

    unsafe impl Send for WinHttpApi {}
    unsafe impl Sync for WinHttpApi {}

    fn winhttp() -> Result<&'static WinHttpApi, HttpError> {
        static API: OnceLock<Result<WinHttpApi, String>> = OnceLock::new();
        let res = API.get_or_init(|| unsafe {
            let module = LoadLibraryW(w!("winhttp.dll"))
                .map_err(|e| format!("LoadLibraryW(winhttp.dll): {e}"))?;
            macro_rules! load_sym {
                ($name:literal, $ty:ty) => {{
                    let p = GetProcAddress(module, s!($name))
                        .ok_or_else(|| format!("GetProcAddress({}) failed", $name))?;
                    std::mem::transmute::<_, $ty>(p)
                }};
            }
            Ok(WinHttpApi {
                open: load_sym!("WinHttpOpen", _),
                close_handle: load_sym!("WinHttpCloseHandle", _),
                set_timeouts: load_sym!("WinHttpSetTimeouts", _),
                connect: load_sym!("WinHttpConnect", _),
                open_request: load_sym!("WinHttpOpenRequest", _),
                add_request_headers: load_sym!("WinHttpAddRequestHeaders", _),
                set_option: load_sym!("WinHttpSetOption", _),
                send_request: load_sym!("WinHttpSendRequest", _),
                receive_response: load_sym!("WinHttpReceiveResponse", _),
                query_headers: load_sym!("WinHttpQueryHeaders", _),
                read_data: load_sym!("WinHttpReadData", _),
            })
        });
        res.as_ref().map_err(|e| HttpError::Transport(e.clone()))
    }

    struct HandleGuard<'a> {
        api: &'a WinHttpApi,
        raw: HInternet,
    }

    impl Drop for HandleGuard<'_> {
        fn drop(&mut self) {
            if !self.raw.is_null() {
                unsafe {
                    let _ = (self.api.close_handle)(self.raw);
                }
            }
        }
    }

    fn to_wide_nul(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(Some(0)).collect()
    }

    fn last_winhttp_error(ctx: &str) -> HttpError {
        let code = unsafe { GetLastError().0 };
        if code == ERROR_WINHTTP_TIMEOUT {
            HttpError::Timeout(format!("{ctx} (winhttp {code})"))
        } else {
            HttpError::Transport(format!("{ctx} (winhttp {code})"))
        }
    }

    fn env_proxy_for(parsed: &ParsedUrl) -> Option<String> {
        if parsed.is_loopback() {
            return None;
        }
        if let Some(no_proxy) = std::env::var("NO_PROXY")
            .ok()
            .or_else(|| std::env::var("no_proxy").ok())
        {
            let host_lower = parsed.host.to_ascii_lowercase();
            for entry in no_proxy.split(',').map(str::trim).filter(|s| !s.is_empty()) {
                let e = entry.to_ascii_lowercase();
                if e == "*" {
                    return None;
                }
                let stripped = e.trim_start_matches('.');
                if host_lower == stripped || host_lower.ends_with(&format!(".{stripped}")) {
                    return None;
                }
            }
        }
        let raw = if parsed.scheme == "https" {
            std::env::var("HTTPS_PROXY")
                .ok()
                .or_else(|| std::env::var("https_proxy").ok())
                .or_else(|| std::env::var("ALL_PROXY").ok())
                .or_else(|| std::env::var("all_proxy").ok())
        } else {
            std::env::var("HTTP_PROXY")
                .ok()
                .or_else(|| std::env::var("http_proxy").ok())
                .or_else(|| std::env::var("ALL_PROXY").ok())
                .or_else(|| std::env::var("all_proxy").ok())
        }?;
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return None;
        }
        // WinHTTP expects `host:port` (without `http://` scheme prefix) for named proxy.
        let cleaned = trimmed
            .strip_prefix("http://")
            .or_else(|| trimmed.strip_prefix("https://"))
            .unwrap_or(trimmed)
            .trim_end_matches('/');
        if cleaned.is_empty() {
            None
        } else {
            Some(cleaned.to_string())
        }
    }

    pub fn execute(
        req: HttpRequest,
        parsed: ParsedUrl,
        trust_loopback_cert: bool,
    ) -> Result<HttpResponse, HttpError> {
        let api = winhttp()?;
        let ua_w = to_wide_nul(req.effective_user_agent());

        let (access_type, proxy_w) = if parsed.is_loopback() {
            (WINHTTP_ACCESS_TYPE_NO_PROXY, None)
        } else if let Some(proxy) = env_proxy_for(&parsed) {
            (WINHTTP_ACCESS_TYPE_NAMED_PROXY, Some(to_wide_nul(&proxy)))
        } else {
            (WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, None)
        };

        let proxy_ptr = proxy_w
            .as_ref()
            .map(|v| v.as_ptr())
            .unwrap_or(std::ptr::null());
        let mut session =
            unsafe { (api.open)(ua_w.as_ptr(), access_type, proxy_ptr, std::ptr::null(), 0) };
        if session.is_null() && access_type == WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY {
            session = unsafe {
                (api.open)(
                    ua_w.as_ptr(),
                    WINHTTP_ACCESS_TYPE_DEFAULT_PROXY,
                    std::ptr::null(),
                    std::ptr::null(),
                    0,
                )
            };
        }
        if session.is_null() {
            return Err(last_winhttp_error("WinHttpOpen failed"));
        }
        let session_guard = HandleGuard { api, raw: session };

        let connect_ms = req.connect_timeout.as_millis().clamp(100, i32::MAX as u128) as i32;
        let send_ms = req.write_timeout.as_millis().clamp(100, i32::MAX as u128) as i32;
        let recv_ms = req.read_timeout.as_millis().clamp(100, i32::MAX as u128) as i32;
        unsafe {
            let _ = (api.set_timeouts)(session_guard.raw, connect_ms, connect_ms, send_ms, recv_ms);
        }

        let host_w = to_wide_nul(&parsed.host);
        let conn = unsafe { (api.connect)(session_guard.raw, host_w.as_ptr(), parsed.port, 0) };
        if conn.is_null() {
            return Err(last_winhttp_error("WinHttpConnect failed"));
        }
        let conn_guard = HandleGuard { api, raw: conn };

        let verb_w = to_wide_nul(req.method);
        let path_w = to_wide_nul(&parsed.path_and_query);
        let flags = if parsed.scheme == "https" {
            WINHTTP_FLAG_SECURE
        } else {
            0
        };
        let request = unsafe {
            (api.open_request)(
                conn_guard.raw,
                verb_w.as_ptr(),
                path_w.as_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null(),
                flags,
            )
        };
        if request.is_null() {
            return Err(last_winhttp_error("WinHttpOpenRequest failed"));
        }
        let req_guard = HandleGuard { api, raw: request };

        // Enable gzip/deflate decompression transparently (option 118 = 0x76, flags 0x03).
        let decomp: u32 = WINHTTP_DECOMPRESSION_FLAG_ALL;
        unsafe {
            let _ = (api.set_option)(
                req_guard.raw,
                WINHTTP_OPTION_DECOMPRESSION,
                (&decomp as *const u32).cast(),
                std::mem::size_of::<u32>() as u32,
            );
        }

        // Strict loopback-only self-signed certificate tolerance for local language servers.
        if trust_loopback_cert && parsed.scheme == "https" && parsed.is_loopback() {
            let sec_flags: u32 = SECURITY_FLAG_IGNORE_UNKNOWN_CA
                | SECURITY_FLAG_IGNORE_CERT_CN_INVALID
                | SECURITY_FLAG_IGNORE_CERT_DATE_INVALID
                | SECURITY_FLAG_IGNORE_CERT_WRONG_USAGE;
            unsafe {
                let _ = (api.set_option)(
                    req_guard.raw,
                    WINHTTP_OPTION_SECURITY_FLAGS,
                    (&sec_flags as *const u32).cast(),
                    std::mem::size_of::<u32>() as u32,
                );
            }
        }

        for (k, v) in &req.headers {
            if k.eq_ignore_ascii_case("user-agent") {
                continue;
            }
            let line = format!("{k}: {v}\r\n");
            let line_w: Vec<u16> = line.encode_utf16().collect();
            unsafe {
                let _ = (api.add_request_headers)(
                    req_guard.raw,
                    line_w.as_ptr(),
                    line_w.len() as u32,
                    WINHTTP_ADDREQ_FLAG_ADD | WINHTTP_ADDREQ_FLAG_REPLACE,
                );
            }
        }

        let body_bytes = req.body.as_deref().unwrap_or(&[]);
        if body_bytes.len() > u32::MAX as usize {
            return Err(HttpError::Transport("request body too large".to_string()));
        }
        let body_ptr = if body_bytes.is_empty() {
            std::ptr::null()
        } else {
            body_bytes.as_ptr().cast()
        };
        let body_len = body_bytes.len() as u32;

        let sent = unsafe {
            (api.send_request)(
                req_guard.raw,
                std::ptr::null(),
                0,
                body_ptr,
                body_len,
                body_len,
                0,
            )
        };
        if sent == 0 {
            return Err(last_winhttp_error("WinHttpSendRequest failed"));
        }

        let received = unsafe { (api.receive_response)(req_guard.raw, std::ptr::null_mut()) };
        if received == 0 {
            return Err(last_winhttp_error("WinHttpReceiveResponse failed"));
        }

        let mut status_code: u32 = 0;
        let mut status_len: u32 = std::mem::size_of::<u32>() as u32;
        let status_ok = unsafe {
            (api.query_headers)(
                req_guard.raw,
                WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                std::ptr::null(),
                (&mut status_code as *mut u32).cast(),
                &mut status_len,
                std::ptr::null_mut(),
            )
        };
        if status_ok == 0 {
            return Err(last_winhttp_error("WinHttpQueryHeaders(status) failed"));
        }

        let headers = read_raw_headers(api, req_guard.raw);

        let mut body = Vec::new();
        let mut chunk = [0u8; 8192];
        loop {
            if body.len() >= req.max_body_bytes {
                break;
            }
            let to_read = chunk.len().min(req.max_body_bytes - body.len()) as u32;
            let mut bytes_read: u32 = 0;
            let ok = unsafe {
                (api.read_data)(
                    req_guard.raw,
                    chunk.as_mut_ptr().cast(),
                    to_read,
                    &mut bytes_read,
                )
            };
            if ok == 0 {
                return Err(last_winhttp_error("WinHttpReadData failed"));
            }
            if bytes_read == 0 {
                break;
            }
            body.extend_from_slice(&chunk[..bytes_read as usize]);
        }

        Ok(HttpResponse {
            status: status_code.min(u16::MAX as u32) as u16,
            headers,
            body,
        })
    }

    fn read_raw_headers(api: &WinHttpApi, req: HInternet) -> Vec<(String, String)> {
        let mut needed: u32 = 0;
        unsafe {
            let _ = (api.query_headers)(
                req,
                WINHTTP_QUERY_RAW_HEADERS_CRLF,
                std::ptr::null(),
                std::ptr::null_mut(),
                &mut needed,
                std::ptr::null_mut(),
            );
            let err = GetLastError().0;
            if err != ERROR_INSUFFICIENT_BUFFER || needed == 0 || needed > 262_144 {
                return Vec::new();
            }
            let u16_len = (needed as usize + 1) / 2;
            let mut buf = vec![0u16; u16_len];
            let mut actual = (u16_len * 2) as u32;
            let ok = (api.query_headers)(
                req,
                WINHTTP_QUERY_RAW_HEADERS_CRLF,
                std::ptr::null(),
                buf.as_mut_ptr().cast(),
                &mut actual,
                std::ptr::null_mut(),
            );
            if ok == 0 {
                return Vec::new();
            }
            let chars = (actual as usize / 2).min(buf.len());
            let raw = String::from_utf16_lossy(&buf[..chars]);
            let mut out = Vec::new();
            for (idx, line) in raw.split("\r\n").enumerate() {
                if idx == 0 || line.is_empty() {
                    continue;
                }
                if let Some((k, v)) = line.split_once(':') {
                    out.push((k.trim().to_ascii_lowercase(), v.trim().to_string()));
                }
            }
            out
        }
    }
}

#[cfg(not(target_os = "windows"))]
mod platform {
    use super::{is_loopback_host, HttpError, HttpRequest, HttpResponse, ParsedUrl};
    use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
    use rustls::crypto::{verify_tls12_signature, verify_tls13_signature, CryptoProvider};
    use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
    use rustls::{ClientConfig, DigitallySignedStruct, Error as RustlsError, SignatureScheme};
    use std::io::Read;
    use std::sync::{Arc, OnceLock};

    #[derive(Debug)]
    struct LoopbackOnlyVerifier {
        provider: Arc<CryptoProvider>,
    }

    impl ServerCertVerifier for LoopbackOnlyVerifier {
        fn verify_server_cert(
            &self,
            _end_entity: &CertificateDer<'_>,
            _intermediates: &[CertificateDer<'_>],
            server_name: &ServerName<'_>,
            _ocsp_response: &[u8],
            _now: UnixTime,
        ) -> Result<ServerCertVerified, RustlsError> {
            let allowed = match server_name {
                ServerName::DnsName(dns) => is_loopback_host(dns.as_ref()),
                ServerName::IpAddress(ip) => match ip {
                    rustls::pki_types::IpAddr::V4(v4) => v4.as_ref() == &[127, 0, 0, 1],
                    rustls::pki_types::IpAddr::V6(v6) => {
                        v6.as_ref() == &[0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1]
                    }
                },
                _ => false,
            };
            if allowed {
                Ok(ServerCertVerified::assertion())
            } else {
                Err(RustlsError::General(
                    "self-signed cert bypass restricted strictly to loopback hosts".to_string(),
                ))
            }
        }

        fn verify_tls12_signature(
            &self,
            message: &[u8],
            cert: &CertificateDer<'_>,
            dss: &DigitallySignedStruct,
        ) -> Result<HandshakeSignatureValid, RustlsError> {
            verify_tls12_signature(
                message,
                cert,
                dss,
                &self.provider.signature_verification_algorithms,
            )
        }

        fn verify_tls13_signature(
            &self,
            message: &[u8],
            cert: &CertificateDer<'_>,
            dss: &DigitallySignedStruct,
        ) -> Result<HandshakeSignatureValid, RustlsError> {
            verify_tls13_signature(
                message,
                cert,
                dss,
                &self.provider.signature_verification_algorithms,
            )
        }

        fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
            self.provider
                .signature_verification_algorithms
                .supported_schemes()
        }
    }

    fn standard_agent() -> &'static ureq::Agent {
        static AGENT: OnceLock<ureq::Agent> = OnceLock::new();
        AGENT.get_or_init(|| {
            ureq::AgentBuilder::new()
                .try_proxy_from_env(true)
                .redirects(5)
                .build()
        })
    }

    fn loopback_tls_agent() -> Result<&'static ureq::Agent, HttpError> {
        static AGENT: OnceLock<Result<ureq::Agent, String>> = OnceLock::new();
        let res = AGENT.get_or_init(|| {
            let provider = Arc::new(rustls::crypto::ring::default_provider());
            let verifier = Arc::new(LoopbackOnlyVerifier {
                provider: Arc::clone(&provider),
            });
            let tls_cfg = ClientConfig::builder_with_provider(provider)
                .with_safe_default_protocol_versions()
                .map_err(|e| format!("rustls protocol versions: {e}"))?
                .dangerous()
                .with_custom_certificate_verifier(verifier)
                .with_no_client_auth();
            Ok(ureq::AgentBuilder::new()
                .tls_config(Arc::new(tls_cfg))
                .redirects(0)
                .build())
        });
        res.as_ref().map_err(|e| HttpError::Transport(e.clone()))
    }

    fn read_ureq_response(
        resp: ureq::Response,
        max_body_bytes: usize,
    ) -> Result<HttpResponse, HttpError> {
        let status = resp.status();
        let headers = resp
            .headers_names()
            .into_iter()
            .filter_map(|name| {
                resp.header(&name)
                    .map(|val| (name.to_ascii_lowercase(), val.to_string()))
            })
            .collect();
        let mut body = Vec::new();
        resp.into_reader()
            .take(max_body_bytes as u64)
            .read_to_end(&mut body)
            .map_err(|e| HttpError::Transport(format!("read response body: {e}")))?;
        Ok(HttpResponse {
            status,
            headers,
            body,
        })
    }

    pub fn execute(
        req: HttpRequest,
        parsed: ParsedUrl,
        trust_loopback_cert: bool,
    ) -> Result<HttpResponse, HttpError> {
        let agent = if trust_loopback_cert && parsed.is_loopback() && parsed.scheme == "https" {
            loopback_tls_agent()?
        } else {
            standard_agent()
        };

        let ua = req.effective_user_agent().to_string();
        let mut ureq_req = agent
            .request(req.method, &req.url)
            .timeout(req.read_timeout.max(req.connect_timeout))
            .set("User-Agent", &ua);
        for (k, v) in &req.headers {
            if k.eq_ignore_ascii_case("user-agent") {
                continue;
            }
            ureq_req = ureq_req.set(k, v);
        }

        let res = if let Some(ref bytes) = req.body {
            ureq_req.send_bytes(bytes)
        } else {
            ureq_req.call()
        };

        match res {
            Ok(resp) => read_ureq_response(resp, req.max_body_bytes),
            Err(ureq::Error::Status(_, resp)) => read_ureq_response(resp, req.max_body_bytes),
            Err(ureq::Error::Transport(t)) => {
                let msg = t.to_string();
                if msg.to_ascii_lowercase().contains("timed out")
                    || msg.to_ascii_lowercase().contains("timeout")
                {
                    Err(HttpError::Timeout(msg))
                } else {
                    Err(HttpError::Transport(msg))
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;

    #[test]
    fn parses_urls_including_ipv6_and_query() {
        let u1 = ParsedUrl::parse("http://127.0.0.1:20128").unwrap();
        assert_eq!(u1.scheme, "http");
        assert_eq!(u1.host, "127.0.0.1");
        assert_eq!(u1.port, 20128);
        assert!(u1.has_explicit_port);
        assert!(u1.is_loopback());
        assert_eq!(u1.path_and_query, "/");
        assert_eq!(u1.host_display(), "127.0.0.1:20128");

        let u2 = ParsedUrl::parse("https://[::1]:44123/exa?a=1#frag").unwrap();
        assert_eq!(u2.scheme, "https");
        assert_eq!(u2.host, "::1");
        assert_eq!(u2.port, 44123);
        assert!(u2.is_loopback());
        assert_eq!(u2.path_and_query, "/exa?a=1");
        assert_eq!(u2.query(), Some("a=1"));
        assert_eq!(u2.host_display(), "[::1]:44123");

        let u3 = ParsedUrl::parse("https://api.example.com").unwrap();
        assert_eq!(u3.port, 443);
        assert!(!u3.has_explicit_port);
        assert!(!u3.is_loopback());
        assert_eq!(u3.host_display(), "api.example.com");

        assert!(ParsedUrl::parse("ftp://example.com").is_err());
        assert!(ParsedUrl::parse("http://example.com:0/").is_err());
    }

    #[test]
    fn encodes_decodes_urls_and_query_params() {
        let raw = "arn:aws:codewhisperer:us-east-1:123/abc+def ghi?x=1";
        let enc = url_encode(raw);
        assert!(!enc.contains(' '));
        assert!(!enc.contains('/'));
        assert!(!enc.contains(':'));
        assert_eq!(url_decode(&enc), raw);
        assert_eq!(url_decode("hello+world%21"), "hello world!");

        let params = parse_query_params("?code=abc%2F123&state=s+1&empty");
        assert_eq!(
            params,
            vec![
                ("code".to_string(), "abc/123".to_string()),
                ("state".to_string(), "s 1".to_string()),
                ("empty".to_string(), String::new()),
            ]
        );

        let built = build_url_with_params(
            "https://example.com/path",
            &[("a", "1 2"), ("b", "x/y")],
        );
        assert_eq!(built, "https://example.com/path?a=1%202&b=x%2Fy");
    }

    #[test]
    fn loopback_get_and_post_roundtrip() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let handle = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut buf = [0u8; 4096];
            let n = stream.read(&mut buf).unwrap();
            let req = String::from_utf8_lossy(&buf[..n]).into_owned();
            assert!(req.starts_with("POST /echo HTTP/1.1"));
            assert!(req.to_ascii_lowercase().contains("user-agent: skive/0.4.0"));
            assert!(req.to_ascii_lowercase().contains("x-test: ok"));
            let body = r#"{"ok":true}"#;
            let resp = format!(
                "HTTP/1.1 201 Created\r\nContent-Type: application/json\r\nX-Reply: pong\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            stream.write_all(resp.as_bytes()).unwrap();
            stream.flush().unwrap();
        });

        let resp = HttpRequest::post(format!("http://127.0.0.1:{port}/echo"))
            .header("X-Test", "ok")
            .body_string("{}")
            .timeout(Duration::from_secs(3))
            .send()
            .unwrap();
        let _ = handle.join();

        assert_eq!(resp.status, 201);
        assert_eq!(resp.header("x-reply"), Some("pong"));
        assert_eq!(resp.text_lossy(), r#"{"ok":true}"#);
    }
}
