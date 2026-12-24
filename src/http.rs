use core::ffi::c_void;
use core::mem::size_of;
use core::ptr::{null, null_mut};

use crate::win32::{to_wide_null, BOOL, LPCWSTR};

type HINTERNET = *mut c_void;

const ACCESS_TYPE_AUTOMATIC_PROXY: u32 = 4;
const FLAG_SECURE: u32 = 0x0080_0000;
const QUERY_STATUS_CODE_AS_NUMBER: u32 = 19 | 0x2000_0000;
const STATUS_OK: u32 = 200;
const TIMEOUT_MS: i32 = 20_000;
const CHUNK_LEN: usize = 64 * 1024;
const USER_AGENT: &str = concat!("SmoothScroll/", env!("CARGO_PKG_VERSION"));

#[link(name = "winhttp")]
extern "system" {
    fn WinHttpOpen(
        agent: LPCWSTR,
        access: u32,
        proxy: LPCWSTR,
        bypass: LPCWSTR,
        flags: u32,
    ) -> HINTERNET;
    fn WinHttpSetTimeouts(
        handle: HINTERNET,
        resolve: i32,
        connect: i32,
        send: i32,
        receive: i32,
    ) -> BOOL;
    fn WinHttpConnect(session: HINTERNET, host: LPCWSTR, port: u16, reserved: u32) -> HINTERNET;
    fn WinHttpOpenRequest(
        connection: HINTERNET,
        verb: LPCWSTR,
        path: LPCWSTR,
        version: LPCWSTR,
        referrer: LPCWSTR,
        accept: *const LPCWSTR,
        flags: u32,
    ) -> HINTERNET;
    fn WinHttpSendRequest(
        request: HINTERNET,
        headers: LPCWSTR,
        headers_len: u32,
        body: *const c_void,
        body_len: u32,
        total_len: u32,
        context: usize,
    ) -> BOOL;
    fn WinHttpReceiveResponse(request: HINTERNET, reserved: *mut c_void) -> BOOL;
    fn WinHttpQueryHeaders(
        request: HINTERNET,
        info: u32,
        name: LPCWSTR,
        buffer: *mut c_void,
        buffer_len: *mut u32,
        index: *mut u32,
    ) -> BOOL;
    fn WinHttpReadData(
        request: HINTERNET,
        buffer: *mut c_void,
        buffer_len: u32,
        read_len: *mut u32,
    ) -> BOOL;
    fn WinHttpCloseHandle(handle: HINTERNET) -> BOOL;
}

struct Handle(HINTERNET);

impl Handle {
    fn new(raw: HINTERNET) -> Option<Self> {
        (!raw.is_null()).then_some(Self(raw))
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            WinHttpCloseHandle(self.0);
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
struct Url<'a> {
    is_secure: bool,
    host: &'a str,
    port: u16,
    path: &'a str,
}

impl<'a> Url<'a> {
    fn parse(url: &'a str) -> Option<Self> {
        let (is_secure, rest) = match url.strip_prefix("https://") {
            Some(rest) => (true, rest),
            None => (false, url.strip_prefix("http://")?),
        };
        let (authority, path) = rest.split_at(rest.find('/')?);
        let default_port = if is_secure { 443 } else { 80 };
        let (host, port) = match authority.split_once(':') {
            Some((host, port)) => (host, port.parse().ok()?),
            None => (authority, default_port),
        };
        (!host.is_empty()).then_some(Self { is_secure, host, port, path })
    }
}

pub fn get(url: &str, max_len: usize) -> Option<Vec<u8>> {
    let url = Url::parse(url)?;
    let agent = to_wide_null(USER_AGENT);
    let host = to_wide_null(url.host);
    let path = to_wide_null(url.path);
    let flags = if url.is_secure { FLAG_SECURE } else { 0 };
    unsafe {
        let session = Handle::new(WinHttpOpen(
            agent.as_ptr(),
            ACCESS_TYPE_AUTOMATIC_PROXY,
            null(),
            null(),
            0,
        ))?;
        WinHttpSetTimeouts(session.0, TIMEOUT_MS, TIMEOUT_MS, TIMEOUT_MS, TIMEOUT_MS);
        let connection = Handle::new(WinHttpConnect(session.0, host.as_ptr(), url.port, 0))?;
        let request = Handle::new(WinHttpOpenRequest(
            connection.0,
            null(),
            path.as_ptr(),
            null(),
            null(),
            null(),
            flags,
        ))?;
        let is_answered = WinHttpSendRequest(request.0, null(), 0, null(), 0, 0, 0) != 0
            && WinHttpReceiveResponse(request.0, null_mut()) != 0;
        if !is_answered || status_code(&request) != Some(STATUS_OK) {
            return None;
        }
        read_body(&request, max_len)
    }
}

fn status_code(request: &Handle) -> Option<u32> {
    let mut status: u32 = 0;
    let mut len = size_of::<u32>() as u32;
    let ok = unsafe {
        WinHttpQueryHeaders(
            request.0,
            QUERY_STATUS_CODE_AS_NUMBER,
            null(),
            (&mut status as *mut u32).cast(),
            &mut len,
            null_mut(),
        )
    };
    (ok != 0).then_some(status)
}

fn read_body(request: &Handle, max_len: usize) -> Option<Vec<u8>> {
    let mut body = Vec::new();
    let mut chunk = vec![0u8; CHUNK_LEN];
    loop {
        let mut len: u32 = 0;
        let ok = unsafe {
            WinHttpReadData(request.0, chunk.as_mut_ptr().cast(), CHUNK_LEN as u32, &mut len)
        };
        if ok == 0 || body.len() + len as usize > max_len {
            return None;
        }
        if len == 0 {
            return Some(body);
        }
        body.extend_from_slice(&chunk[..len as usize]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::thread;

    fn serve_once(response: &'static [u8]) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").expect("port is free");
        let port = listener.local_addr().expect("has address").port();
        thread::spawn(move || {
            if let Ok((mut stream, _)) = listener.accept() {
                let _ = stream.read(&mut [0u8; 2048]);
                let _ = stream.write_all(response);
            }
        });
        format!("http://127.0.0.1:{port}/file")
    }

    #[test]
    fn parses_urls() {
        let url = Url::parse("https://api.github.com/repos/a").expect("valid");
        assert_eq!((url.is_secure, url.host, url.port, url.path), (true, "api.github.com", 443, "/repos/a"));
        assert_eq!(Url::parse("http://localhost:8080/x").map(|url| url.port), Some(8080));
        assert_eq!(Url::parse("ftp://a/b"), None);
        assert_eq!(Url::parse("https://nopath"), None);
    }

    #[test]
    fn reads_a_body_and_enforces_status_and_size() {
        let ok = b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\nConnection: close\r\n\r\nhello";
        assert_eq!(get(&serve_once(ok), 5).as_deref(), Some(&b"hello"[..]));
        assert_eq!(get(&serve_once(ok), 4), None);
        let missing = b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
        assert_eq!(get(&serve_once(missing), 5), None);
    }
}
