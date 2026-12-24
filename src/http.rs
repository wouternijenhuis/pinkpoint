//! HTTPS requests to League's services on this computer. There is no way to reach another host.

use crate::shell::wide;
use serde_json::Value;
use std::ffi::c_void;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Networking::WinHttp::{
    SECURITY_FLAG_IGNORE_CERT_CN_INVALID, SECURITY_FLAG_IGNORE_CERT_DATE_INVALID,
    SECURITY_FLAG_IGNORE_CERT_WRONG_USAGE, SECURITY_FLAG_IGNORE_UNKNOWN_CA,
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

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: the handle is ours and is closed once.
        unsafe { WinHttpCloseHandle(self.0) };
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

    /// Returns the answer to a successful request. An empty answer is `Value::Null`.
    pub fn send(
        &self,
        method: &str,
        port: u16,
        path: &str,
        headers: &str,
        body: &str,
    ) -> Option<Value> {
        let (method, path, headers) = (wide(method), wide(path), wide(headers));
        // SAFETY: all texts end with a zero and outlive the calls. `status` and `buffer` have the
        // sizes that are passed along. Dropping closes the handles in the right order.
        unsafe {
            let connection = Handle::new(WinHttpConnect(self.0.0, w!("127.0.0.1"), port, 0))?;
            let request = Handle::new(WinHttpOpenRequest(
                connection.0,
                method.as_ptr(),
                path.as_ptr(),
                null(),
                null(),
                null(),
                WINHTTP_FLAG_SECURE,
            ))?;
            // League signs its own certificates. That is safe here, as nothing leaves the computer.
            request.set(
                WINHTTP_OPTION_SECURITY_FLAGS,
                SECURITY_FLAG_IGNORE_UNKNOWN_CA
                    | SECURITY_FLAG_IGNORE_CERT_CN_INVALID
                    | SECURITY_FLAG_IGNORE_CERT_DATE_INVALID
                    | SECURITY_FLAG_IGNORE_CERT_WRONG_USAGE,
            );
            let length = body.len() as u32;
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
                return None;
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
            if !(200..300).contains(&status) {
                return None;
            }
            let mut answer = Vec::new();
            let mut buffer = [0u8; 16 * 1024];
            loop {
                let mut read = 0;
                let room = buffer.len() as u32;
                if WinHttpReadData(request.0, buffer.as_mut_ptr().cast(), room, &mut read) == 0 {
                    return None;
                }
                if read == 0 {
                    break;
                }
                answer.extend_from_slice(&buffer[..read as usize]);
            }
            if answer.is_empty() {
                return Some(Value::Null);
            }
            serde_json::from_slice(&answer).ok()
        }
    }
}
