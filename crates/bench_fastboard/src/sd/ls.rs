//! `ls` and the FatFs-style date it prints.

use super::params::shift;
use super::{CommandOutput, SdCard};
use std::fs::Metadata;
use std::os::unix::fs::PermissionsExt;
use std::time::UNIX_EPOCH;

/// Days since 1970-01-01 to (year, month, day), proleptic Gregorian.
pub(super) fn civil(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

/// The `Y/MM/DD HH:MM` the firmware prints for a modification time (FatFs range 1980..2107, UTC).
fn stamp(meta: &Metadata) -> String {
    let secs = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_secs() as i64);
    let (mut y, mut m, mut d) = civil(secs.div_euclid(86_400));
    let rem = secs.rem_euclid(86_400);
    if y < 1980 {
        (y, m, d) = (1980, 1, 1);
    }
    if y > 2107 {
        (y, m, d) = (2107, 12, 31);
    }
    format!("{y}/{m:02}/{d:02} {:02}:{:02}", rem / 3600, rem % 3600 / 60)
}

pub(super) fn ls(card: &SdCard, params: &mut String, out: &mut CommandOutput) {
    let mut path = String::new();
    let mut opts = String::new();
    while !params.is_empty() {
        let s = shift(params);
        if s.starts_with('-') {
            opts.push_str(&s);
        } else {
            path = s;
            if !params.is_empty() {
                path.push(' ');
                path.push_str(params);
            }
            break;
        }
    }
    let simple = opts.contains("-1");
    let fail = |out: &mut CommandOutput, code: u8| {
        out.say(&format!("Could not open directory {path} ({code})\n"));
        out.ok = true;
    };
    let host = match card.host_path(&path) {
        Ok(h) => h,
        Err(e) => return fail(out, e.fresult()),
    };
    let Ok(read) = std::fs::read_dir(&host) else { return fail(out, 5) };
    let entries: Vec<(String, Metadata)> = read
        .flatten()
        .filter_map(|e| {
            let meta = std::fs::symlink_metadata(e.path()).ok()?;
            (meta.is_dir() || meta.is_file()).then(|| (e.file_name().to_string_lossy().into_owned(), meta))
        })
        .collect();
    let (mut files, mut bytes, mut dirs) = (0_u64, 0_u64, 0_u64);
    for (name, meta) in &entries {
        if simple {
            out.say(&format!("{name}{}\n", if meta.is_dir() { "/" } else { "" }));
            continue;
        }
        let size = if meta.is_dir() { 0 } else { meta.len() };
        if meta.is_dir() {
            dirs += 1;
        } else {
            files += 1;
            bytes += size;
        }
        let read_only = meta.permissions().mode() & 0o200 == 0;
        out.say(&format!(
            "{}{}--- {} {size:>9}  {name}\n",
            if meta.is_dir() { 'D' } else { '-' },
            if read_only { 'R' } else { '-' },
            stamp(meta),
        ));
    }
    out.ok = simple;
    if !simple {
        // `DWORD p1` sums the sizes in 32 bits.
        let bytes = bytes % (1 << 32);
        out.say(&format!("{files:>4} File(s),{bytes:>10} bytes total\n{dirs:>4} Dir(s)"));
        out.say(&format!(", {:>10} bytes free\n", card.free_bytes()));
    }
}
