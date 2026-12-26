//! What League told earlier, kept compressed on this PC for when it is closed. Each player has a
//! folder of their own, so everything about one goes away together.

use serde_json::{Value, json};
use std::ffi::c_void;
use std::fs;
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use windows_sys::Win32::Storage::Compression::{
    COMPRESS_ALGORITHM_LZMS, CloseCompressor, CloseDecompressor, Compress, CreateCompressor,
    CreateDecompressor, Decompress,
};

use crate::lcu::now;
use crate::shell;

/// A damaged file must not ask for all memory.
const LARGEST: usize = 64 * 1024 * 1024;
const MOST_RECENT: usize = 20;

pub fn folder() -> Option<PathBuf> {
    Some(shell::data_folder()?.join("saved"))
}

/// `name` is a path inside the folder, from numbers and names that were checked before.
pub fn keep(name: &str, data: &Value) {
    if let Some(folder) = folder() {
        let _ = write(&folder.join(name), data, now());
    }
}

/// The data, and when League told it.
pub fn recall(name: &str) -> Option<(Value, i64)> {
    read(&folder()?.join(name))
}

pub fn has(name: &str) -> bool {
    folder().is_some_and(|folder| folder.join(name).is_file())
}

pub fn forget(name: &str) {
    if let Some(folder) = folder() {
        let _ = fs::remove_dir_all(folder.join(name));
    }
}

/// Other players whose profile was opened, last one first. `own` are the user's accounts.
pub fn recent(own: &[String]) -> Vec<Value> {
    let mut all: Vec<Value> = players(own)
        .iter()
        .filter_map(|puuid| {
            let (one, at) = recall(&format!("{puuid}/profile"))?;
            Some(
                json!({"puuid": puuid, "name": one["name"], "tag": one["tag"],
                "icon": one["icon"], "saved_at": at}),
            )
        })
        .collect();
    all.sort_by_key(|one| std::cmp::Reverse(one["saved_at"].as_i64()));
    all
}

/// Forgets who was opened long ago. `keep` are the user's accounts and whom they follow.
pub fn tidy(keep: &[String]) {
    for old in recent(keep).iter().skip(MOST_RECENT) {
        if let Some(puuid) = old["puuid"].as_str() {
            forget(puuid);
        }
    }
}

fn players(without: &[String]) -> Vec<String> {
    let entries = folder().and_then(|folder| fs::read_dir(folder).ok());
    entries
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| entry.path().join("profile").is_file())
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter(|name| !without.contains(name))
        .collect()
}

fn write(file: &Path, data: &Value, at: i64) -> Option<()> {
    let packed = pack(json!({"at": at, "data": data}).to_string().as_bytes())?;
    fs::create_dir_all(file.parent()?).ok()?;
    // Two threads can save the same answer.
    let copy = file.with_extension(format!("{:?}", std::thread::current().id()));
    fs::write(&copy, packed).ok()?;
    fs::rename(copy, file).ok()
}

fn read(file: &Path) -> Option<(Value, i64)> {
    let mut kept: Value = serde_json::from_slice(&unpack(&fs::read(file).ok()?)?).ok()?;
    Some((kept["data"].take(), kept["at"].as_i64()?))
}

fn pack(text: &[u8]) -> Option<Vec<u8>> {
    let mut packed = vec![0; text.len() + 1024];
    let mut size = 0;
    // SAFETY: the pointers and lengths belong to the two buffers, and the handle is closed.
    let done = unsafe {
        let mut handle = null_mut();
        if CreateCompressor(COMPRESS_ALGORITHM_LZMS, null(), &mut handle) == 0 {
            return None;
        }
        let from = text.as_ptr().cast::<c_void>();
        let to = packed.as_mut_ptr().cast();
        let done = Compress(handle, from, text.len(), to, packed.len(), &mut size);
        CloseCompressor(handle);
        done
    };
    packed.truncate(size);
    (done != 0).then_some(packed)
}

fn unpack(packed: &[u8]) -> Option<Vec<u8>> {
    // SAFETY: the pointers and lengths belong to the two buffers, and the handle is closed.
    unsafe {
        let mut handle = null_mut();
        if CreateDecompressor(COMPRESS_ALGORITHM_LZMS, null(), &mut handle) == 0 {
            return None;
        }
        let from = packed.as_ptr().cast::<c_void>();
        let mut size = 0;
        // Without a place to write to, it only tells the size.
        Decompress(handle, from, packed.len(), null_mut(), 0, &mut size);
        let mut text = vec![0; if size > LARGEST { 0 } else { size }];
        let to = text.as_mut_ptr().cast();
        let done = Decompress(handle, from, packed.len(), to, text.len(), &mut size);
        CloseDecompressor(handle);
        (done != 0 && size == text.len()).then_some(text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_answers_small_and_refuses_damaged_ones() {
        let folder = std::env::temp_dir().join(format!("pinkpoint-saved-{}", std::process::id()));
        let file = folder.join("one/match-1");
        let data = json!({"kills": vec![json!({"champion": 54, "gold": 12000}); 500]});
        write(&file, &data, 7).unwrap();
        assert_eq!(read(&file), Some((data.clone(), 7)));
        let size = fs::metadata(&file).unwrap().len() as usize;
        assert!(size * 20 < data.to_string().len(), "{size}");
        let whole = fs::read(&file).unwrap();
        for broken in [&whole[..size / 2], b"", b"no such thing"] {
            fs::write(&file, broken).unwrap();
            assert_eq!(read(&file), None);
        }
        fs::remove_dir_all(folder).unwrap();
    }
}
