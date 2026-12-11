//! Long file names, short-name checksums and FAT timestamps.
#![allow(unsafe_code, missing_docs, unused_imports, clippy::pedantic)]
use crate::{common::*, geometry::*, reader::*, sys::*, tree::*, writer::*};
use std::collections::BTreeSet;
use std::ffi::{CStr, CString};
use std::fs::File;
use std::io::{self, Read};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::os::unix::fs::FileExt;
use std::path::PathBuf;
// ---- long file names -------------------------------------------------------------------------

pub(crate) fn utf8_to_utf16(text: &str) -> Option<Vec<u16>> {
    if text.contains('\0') {
        return None;
    }
    Some(text.encode_utf16().collect())
}

pub(crate) fn utf16_to_utf8(units: &[u16]) -> Option<String> {
    let text = String::from_utf16(units).ok()?;
    (!text.contains('\0')).then_some(text)
}

pub(crate) fn forbidden_in_fat_name(c: u16) -> bool {
    c < 0x20 || matches!(c, 0x5C | 0x2F | 0x3A | 0x2A | 0x3F | 0x22 | 0x3C | 0x3E | 0x7C)
}

pub(crate) fn short_char(c: u8) -> bool {
    c.is_ascii_uppercase() || c.is_ascii_digit() || (c != 0 && b" !#$%&'()-@^_`{}~".contains(&c))
}

pub(crate) fn short_checksum(name: &[u8]) -> u8 {
    let mut sum = 0u8;
    for byte in &name[..11] {
        sum = ((sum & 1) << 7).wrapping_add(sum >> 1).wrapping_add(*byte);
    }
    sum
}

/// Seconds since the epoch to (FAT date, FAT time), UTC.
pub(crate) fn fat_time(seconds: i64) -> (u32, u32) {
    let mut parts: libc::tm = unsafe { std::mem::zeroed() };
    let time = seconds as libc::time_t;
    // SAFETY: both pointers refer to live, properly sized values.
    unsafe { libc::gmtime_r(&time, &mut parts) };
    if parts.tm_year < 80 {
        return ((1 << 5) | 1, 0);
    }
    let date = (((parts.tm_year.min(207) - 80) as u32) << 9)
        | (((parts.tm_mon + 1) as u32) << 5)
        | parts.tm_mday as u32;
    let time_value =
        ((parts.tm_hour as u32) << 11) | ((parts.tm_min as u32) << 5) | (parts.tm_sec as u32 / 2);
    (date, time_value)
}

pub(crate) fn unix_time(date: u32, time_value: u32) -> i64 {
    let mut parts: libc::tm = unsafe { std::mem::zeroed() };
    parts.tm_year = ((date >> 9) & 0x7F) as i32 + 80;
    parts.tm_mon = (((date >> 5) & 0xF) as i32 - 1).max(0);
    parts.tm_mday = ((date & 0x1F) as i32).max(1);
    parts.tm_hour = ((time_value >> 11) & 0x1F) as i32;
    parts.tm_min = ((time_value >> 5) & 0x3F) as i32;
    parts.tm_sec = ((time_value & 0x1F) * 2) as i32;
    // SAFETY: `parts` is a valid tm.
    unsafe { libc::timegm(&mut parts) }
}

pub(crate) fn sanitize_short(text: &str) -> String {
    let mut result = String::new();
    for c in text.bytes() {
        if c == b' ' || c == b'.' {
            continue;
        }
        let upper = c.to_ascii_uppercase();
        result.push(if c < 128 && short_char(upper) { upper as char } else { '_' });
    }
    result
}

pub(crate) fn assign_names(directory: &mut Node) -> Fat32Result {
    let mut used: BTreeSet<[u8; 11]> = BTreeSet::new();
    for child in &mut directory.children {
        let long = match utf8_to_utf16(&child.name) {
            Some(units) if !units.is_empty() && units.len() <= MAX_NAME_UTF16 => units,
            _ => return fail(libc::EINVAL, format!("unsupported file name: {}", child.name)),
        };
        if long.iter().any(|c| forbidden_in_fat_name(*c)) {
            return fail(libc::EINVAL, format!("file name has characters FAT cannot store: {}", child.name));
        }
        if matches!(long.last(), Some(0x2E | 0x20)) {
            return fail(libc::EINVAL, format!("file name ends in a dot or space: {}", child.name));
        }
        child.long_name = long;
        let (base, ext) = match child.name.rfind('.') {
            Some(dot) => (&child.name[..dot], &child.name[dot + 1..]),
            None => (child.name.as_str(), ""),
        };
        let all_short = |part: &str| part.bytes().all(|c| short_char(c) && c != b' ');
        let exact = !base.is_empty()
            && base.len() <= 8
            && ext.len() <= 3
            && all_short(base)
            && all_short(ext)
            && !base.contains('.');
        let mut chosen = [b' '; 11];
        if exact {
            chosen[..base.len()].copy_from_slice(base.as_bytes());
            chosen[8..8 + ext.len()].copy_from_slice(ext.as_bytes());
        }
        if !exact || used.contains(&chosen) {
            child.needs_long = true;
            let stem = child.name.trim_start_matches('.');
            let (basis, extension) = match stem.rfind('.') {
                Some(dot) => (sanitize_short(&stem[..dot]), sanitize_short(&stem[dot + 1..])),
                None => (sanitize_short(stem), String::new()),
            };
            let basis = if basis.is_empty() { "_".to_string() } else { basis };
            let extension: String = extension.chars().take(3).collect();
            let mut n = 1u32;
            loop {
                let tail = format!("~{n}");
                chosen = [b' '; 11];
                let head: String = basis.chars().take(8 - tail.len()).collect();
                chosen[..head.len()].copy_from_slice(head.as_bytes());
                chosen[head.len()..head.len() + tail.len()].copy_from_slice(tail.as_bytes());
                chosen[8..8 + extension.len()].copy_from_slice(extension.as_bytes());
                if !used.contains(&chosen) {
                    break;
                }
                if n > 999_999 {
                    return fail(libc::ENAMETOOLONG, format!("no free short name for {}", child.name));
                }
                n += 1;
            }
        }
        used.insert(chosen);
        child.short_name = chosen;
    }
    Ok(())
}
