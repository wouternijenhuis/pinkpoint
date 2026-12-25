//! HTTPS requests to Riot's API and to Data Dragon, with certificates checked and no redirects.
//! The key is sent to `*.api.riotgames.com` only, in a header, and is never shown.

use crate::limit::{Limiter, Next, next};
use crate::quiet::Quiet;
use std::collections::HashMap;
use std::ffi::c_void;
use std::ptr::{null, null_mut};
use std::time::{Duration, Instant};
use windows_sys::Win32::Networking::WinHttp::{
    INTERNET_DEFAULT_HTTPS_PORT, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
    WINHTTP_DECOMPRESSION_FLAG_GZIP, WINHTTP_FLAG_SECURE, WINHTTP_OPTION_DECOMPRESSION,
    WINHTTP_OPTION_REDIRECT_POLICY, WINHTTP_OPTION_REDIRECT_POLICY_NEVER,
    WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_RETRY_AFTER, WINHTTP_QUERY_STATUS_CODE,
    WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest, WinHttpQueryHeaders,
    WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest, WinHttpSetOption,
    WinHttpSetTimeouts,
};
use windows_sys::w;

const RIOT: &str = ".api.riotgames.com";
pub const DATA_DRAGON: &str = "ddragon.leagueoflegends.com";
/// Far more than any answer that is asked for, so that a wrong one cannot fill the memory.
const LARGEST_ANSWER: usize = 64 * 1024 * 1024;

#[derive(Debug, PartialEq, Eq)]
pub enum Stop {
    /// The time given with `--minutes` is over.
    TimeUp,
    /// Pinkpoint or the user asked for it.
    Asked,
    Refused,
}

struct Handle(*mut c_void);

impl Handle {
    fn new(raw: *mut c_void) -> Option<Self> {
        (!raw.is_null()).then_some(Self(raw))
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: the handle is ours and is closed once.
        unsafe { WinHttpCloseHandle(self.0) };
    }
}

struct Answer {
    status: u32,
    retry_after: Option<u32>,
    body: Vec<u8>,
}

pub struct Client {
    session: Handle,
    key: String,
    limiters: HashMap<&'static str, Limiter>,
    start: Instant,
    deadline: Option<Instant>,
    pub quiet: Quiet,
    /// Whether the last request got no answer at all.
    pub offline: bool,
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

impl Client {
    pub fn new(key: String, deadline: Option<Instant>, quiet: Quiet) -> Option<Self> {
        // SAFETY: the texts are static or null. The timeouts are in milliseconds, and the option
        // takes one 32-bit number.
        let session = unsafe {
            let session = Handle::new(WinHttpOpen(
                w!("pinkpoint-stats"),
                WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
                null(),
                null(),
                0,
            ))?;
            WinHttpSetTimeouts(session.0, 10_000, 10_000, 30_000, 30_000);
            let never = WINHTTP_OPTION_REDIRECT_POLICY_NEVER;
            if WinHttpSetOption(
                session.0,
                WINHTTP_OPTION_REDIRECT_POLICY,
                (&raw const never).cast(),
                4,
            ) == 0
            {
                return None;
            }
            // Matches are large. Without this they still arrive, only slower.
            let packed = WINHTTP_DECOMPRESSION_FLAG_GZIP;
            WinHttpSetOption(
                session.0,
                WINHTTP_OPTION_DECOMPRESSION,
                (&raw const packed).cast(),
                4,
            );
            session
        };
        Some(Self {
            session,
            key,
            limiters: HashMap::new(),
            start: Instant::now(),
            deadline,
            quiet,
            offline: false,
        })
    }

    /// Called before each request. Waits while League runs a game, so it never takes from its
    /// connection.
    pub fn ready(&self) -> Result<(), Stop> {
        self.pause(0)?;
        while self.quiet.in_game() {
            self.quiet.tell("paused");
            self.pause(5_000)?;
        }
        Ok(())
    }

    /// Waits, but not beyond the end of the run.
    pub fn pause(&self, milliseconds: u64) -> Result<(), Stop> {
        let wait = Duration::from_millis(milliseconds);
        let left = self
            .deadline
            .map(|deadline| deadline.saturating_duration_since(Instant::now()));
        let over = left.is_some_and(|left| left <= wait);
        if !self.quiet.sleep(left.map_or(wait, |left| left.min(wait))) {
            return Err(Stop::Asked);
        }
        if over { Err(Stop::TimeUp) } else { Ok(()) }
    }

    /// Asks `<route>.api.riotgames.com`, within Riot's limits. `Ok(None)` if this one request
    /// cannot be had.
    pub fn riot(&mut self, route: &'static str, path: &str) -> Result<Option<Vec<u8>>, Stop> {
        let host = format!("{route}{RIOT}");
        let mut failed = 0;
        loop {
            self.ready()?;
            let now = self.start.elapsed().as_millis() as u64;
            let wait = self.limiters.entry(route).or_default().wait(now);
            if wait > 0 {
                self.pause(wait)?;
                continue;
            }
            self.limiters.entry(route).or_default().sent(now);
            let answer = self.send(&host, path);
            let status = answer.as_ref().map(|answer| answer.status);
            let retry_after = answer.as_ref().and_then(|answer| answer.retry_after);
            self.offline = status.is_none();
            if status.is_some_and(|status| status < 500 && status != 401 && status != 403) {
                self.quiet.tell("counting");
            } else if status.is_none() {
                self.quiet.tell("offline");
            }
            match next(status, retry_after, failed) {
                Next::Use => return Ok(answer.map(|answer| answer.body)),
                Next::Refused => return Err(Stop::Refused),
                Next::Slow(wait) => {
                    println!("Riot asks to slow down. Waiting {} seconds.", wait / 1000);
                    self.pause(wait)?;
                }
                Next::Again(wait) => {
                    failed += 1;
                    self.pause(wait)?;
                }
                Next::GiveUp => {
                    // The path is left out on purpose, as it can name a player.
                    match status {
                        Some(status) => println!("Skipped a request that Riot answered {status}."),
                        None => println!("Skipped a request. Is there an internet connection?"),
                    }
                    return Ok(None);
                }
            }
        }
    }

    /// A public file from Data Dragon. No key is sent.
    pub fn data_dragon(&self, path: &str) -> Result<Option<Vec<u8>>, Stop> {
        let mut failed = 0;
        loop {
            self.ready()?;
            let answer = self.send(DATA_DRAGON, path);
            let status = answer.as_ref().map(|answer| answer.status);
            match next(status, None, failed) {
                Next::Use => return Ok(answer.map(|answer| answer.body)),
                Next::Again(wait) => {
                    failed += 1;
                    self.pause(wait)?;
                }
                _ => return Ok(None),
            }
        }
    }

    /// One `GET`. `None` if no complete answer arrived.
    fn send(&self, host: &str, path: &str) -> Option<Answer> {
        let headers = if host.ends_with(RIOT) {
            format!("X-Riot-Token: {}", self.key)
        } else {
            String::new()
        };
        let (host, path, headers, method) = (wide(host), wide(path), wide(&headers), wide("GET"));
        // SAFETY: all texts end with a zero and outlive the calls, and the header length leaves
        // that zero out. `status`, `after` and `buffer` have the sizes that are passed along.
        // Dropping closes the request before its connection.
        unsafe {
            let connection = Handle::new(WinHttpConnect(
                self.session.0,
                host.as_ptr(),
                INTERNET_DEFAULT_HTTPS_PORT,
                0,
            ))?;
            let request = Handle::new(WinHttpOpenRequest(
                connection.0,
                method.as_ptr(),
                path.as_ptr(),
                null(),
                null(),
                null(),
                WINHTTP_FLAG_SECURE,
            ))?;
            if WinHttpSendRequest(
                request.0,
                if headers.len() > 1 {
                    headers.as_ptr()
                } else {
                    null()
                },
                headers.len() as u32 - 1,
                null(),
                0,
                0,
                0,
            ) == 0
                || WinHttpReceiveResponse(request.0, null_mut()) == 0
            {
                return None;
            }
            let number = |query: u32| {
                let (mut value, mut size) = (0u32, 4u32);
                let found = WinHttpQueryHeaders(
                    request.0,
                    query | WINHTTP_QUERY_FLAG_NUMBER,
                    null(),
                    (&raw mut value).cast(),
                    &mut size,
                    null_mut(),
                );
                (found != 0).then_some(value)
            };
            let status = number(WINHTTP_QUERY_STATUS_CODE)?;
            let retry_after = number(WINHTTP_QUERY_RETRY_AFTER);
            let mut body = Vec::new();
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
                body.extend_from_slice(&buffer[..read as usize]);
                if body.len() > LARGEST_ANSWER {
                    return None;
                }
            }
            Some(Answer {
                status,
                retry_after,
                body,
            })
        }
    }
}
