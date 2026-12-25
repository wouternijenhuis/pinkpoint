//! HTTPS requests. `Http` only reaches League's services on this computer. `Web` only reads public
//! pages, and is for updates.

use crate::shell::wide;
use std::ffi::c_void;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Networking::WinHttp::{
    INTERNET_DEFAULT_HTTPS_PORT, SECURITY_FLAG_IGNORE_CERT_CN_INVALID,
    SECURITY_FLAG_IGNORE_CERT_DATE_INVALID, SECURITY_FLAG_IGNORE_CERT_WRONG_USAGE,
    SECURITY_FLAG_IGNORE_UNKNOWN_CA, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
    WINHTTP_ACCESS_TYPE_NO_PROXY, WINHTTP_FLAG_SECURE, WINHTTP_OPTION_REDIRECT_POLICY,
    WINHTTP_OPTION_REDIRECT_POLICY_NEVER, WINHTTP_OPTION_SECURITY_FLAGS, WINHTTP_QUERY_FLAG_NUMBER,
    WINHTTP_QUERY_STATUS_CODE, WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest,
    WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest,
    WinHttpSetOption, WinHttpSetTimeouts,
};
use windows_sys::w;

struct Handle(*mut c_void);

impl Handle {
    fn new(raw: *mut c_void) -> Option<Self> {
        (!raw.is_null()).then_some(Self(raw))
    }

    fn set(&self, option: u32, value: u32) {
        // SAFETY: both options that are used here take one 32-bit number.
        unsafe { WinHttpSetOption(self.0, option, (&raw const value).cast(), 4) };
    }
}

// SAFETY: WinHTTP handles may be used from any thread.
unsafe impl Send for Handle {}
unsafe impl Sync for Handle {}

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: the handle is ours and is closed once.
        unsafe { WinHttpCloseHandle(self.0) };
    }
}

/// Sends the request and reads the whole answer, up to `most` bytes.
fn answer(
    request: &Handle,
    headers: &[u16],
    body: &str,
    most: u64,
) -> Result<(u32, Vec<u8>), Failure> {
    let length = body.len() as u32;
    // SAFETY: `headers` ends with a zero, which its length leaves out. `status` and `buffer` have
    // the sizes that are passed along.
    unsafe {
        if WinHttpSendRequest(
            request.0,
            headers.as_ptr(),
            headers.len() as u32 - 1,
            body.as_ptr().cast(),
            length,
            length,
            0,
        ) == 0
            || WinHttpReceiveResponse(request.0, null_mut()) == 0
        {
            return Err(Failure::Offline);
        }
        let (mut status, mut size) = (0u32, 4u32);
        WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            null(),
            (&raw mut status).cast(),
            &mut size,
            null_mut(),
        );
        let mut answer = Vec::new();
        let mut buffer = [0u8; 16 * 1024];
        loop {
            let mut read = 0;
            let room = buffer.len() as u32;
            if WinHttpReadData(request.0, buffer.as_mut_ptr().cast(), room, &mut read) == 0 {
                return Err(Failure::Offline);
            }
            if read == 0 {
                return Ok((status, answer));
            }
            answer.extend_from_slice(&buffer[..read as usize]);
            if answer.len() as u64 > most {
                return Err(Failure::Wrong);
            }
        }
    }
}

/// Why there is no answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    /// No connection, or no safe one.
    Offline,
    Status(u32),
    /// Not what was asked for, such as a file that is too large.
    Wrong,
}

/// Reads from the internet. Windows checks the certificate, and never follows a redirect from
/// HTTPS to HTTP.
pub struct Web(Handle);

impl Web {
    pub fn new() -> Option<Self> {
        // SAFETY: the texts are static. The timeouts are in milliseconds.
        unsafe {
            let session = Handle::new(WinHttpOpen(
                w!("Pinkpoint"),
                WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
                null(),
                null(),
                0,
            ))?;
            WinHttpSetTimeouts(session.0, 10_000, 10_000, 15_000, 15_000);
            Some(Self(session))
        }
    }

    pub fn get(&self, host: &str, path: &str, most: u64) -> Result<Vec<u8>, Failure> {
        let (host, path) = (wide(host), wide(path));
        // SAFETY: both texts end with a zero and outlive the calls. Dropping closes the handles in
        // the right order.
        let (status, answer) = unsafe {
            let connection = Handle::new(WinHttpConnect(
                self.0.0,
                host.as_ptr(),
                INTERNET_DEFAULT_HTTPS_PORT,
                0,
            ))
            .ok_or(Failure::Offline)?;
            let request = Handle::new(WinHttpOpenRequest(
                connection.0,
                w!("GET"),
                path.as_ptr(),
                null(),
                null(),
                null(),
                WINHTTP_FLAG_SECURE,
            ))
            .ok_or(Failure::Offline)?;
            answer(&request, &wide(""), "", most)?
        };
        match status {
            200 => Ok(answer),
            _ => Err(Failure::Status(status)),
        }
    }
}

pub struct Http(Handle);

impl Http {
    pub fn new() -> Option<Self> {
        // SAFETY: the texts are static. The timeouts are in milliseconds.
        unsafe {
            let session = Handle::new(WinHttpOpen(
                w!("Pinkpoint"),
                WINHTTP_ACCESS_TYPE_NO_PROXY,
                null(),
                null(),
                0,
            ))?;
            WinHttpSetTimeouts(session.0, 1000, 1000, 2000, 4000);
            session.set(
                WINHTTP_OPTION_REDIRECT_POLICY,
                WINHTTP_OPTION_REDIRECT_POLICY_NEVER,
            );
            Some(Self(session))
        }
    }

    /// Returns the answer to a successful request.
    pub fn send(
        &self,
        method: &str,
        port: u16,
        path: &str,
        headers: &str,
        body: &str,
    ) -> Option<Vec<u8>> {
        self.ask(method, port, path, headers, body).ok()
    }

    /// Like `send`, for when it matters why there is no answer.
    pub fn ask(
        &self,
        method: &str,
        port: u16,
        path: &str,
        headers: &str,
        body: &str,
    ) -> Result<Vec<u8>, Failure> {
        let (method, path, headers) = (wide(method), wide(path), wide(headers));
        // SAFETY: all texts end with a zero and outlive the calls. Dropping closes the handles in
        // the right order.
        unsafe {
            let connection = Handle::new(WinHttpConnect(self.0.0, w!("127.0.0.1"), port, 0))
                .ok_or(Failure::Offline)?;
            let request = Handle::new(WinHttpOpenRequest(
                connection.0,
                method.as_ptr(),
                path.as_ptr(),
                null(),
                null(),
                null(),
                WINHTTP_FLAG_SECURE,
            ))
            .ok_or(Failure::Offline)?;
            // League signs its own certificates. That is safe here, as nothing leaves the computer.
            request.set(
                WINHTTP_OPTION_SECURITY_FLAGS,
                SECURITY_FLAG_IGNORE_UNKNOWN_CA
                    | SECURITY_FLAG_IGNORE_CERT_CN_INVALID
                    | SECURITY_FLAG_IGNORE_CERT_DATE_INVALID
                    | SECURITY_FLAG_IGNORE_CERT_WRONG_USAGE,
            );
            let (status, answer) = answer(&request, &headers, body, u64::MAX)?;
            if (200..300).contains(&status) {
                Ok(answer)
            } else {
                Err(Failure::Status(status))
            }
        }
    }
}
