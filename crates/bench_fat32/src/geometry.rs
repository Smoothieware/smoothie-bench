//! Volume geometry and boot/FSInfo sectors.
#![allow(unsafe_code, missing_docs, unused_imports, clippy::pedantic)]
use crate::{common::*, names::*, reader::*, sys::*, tree::*, writer::*};
use std::collections::BTreeSet;
use std::ffi::{CStr, CString};
use std::fs::File;
use std::io::{self, Read};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::os::unix::fs::FileExt;
use std::path::PathBuf;
#[derive(Clone, Copy, Default)]
pub(crate) struct Geometry {
    pub(crate) total_sectors: u32,
    pub(crate) sectors_per_cluster: u32,
    pub(crate) fat_sectors: u32,
    pub(crate) clusters: u32,
}

impl Geometry {
    pub(crate) fn data_start(&self) -> u32 {
        RESERVED + 2 * self.fat_sectors
    }
    pub(crate) fn cluster_bytes(&self) -> u64 {
        u64::from(self.sectors_per_cluster) * u64::from(SECTOR)
    }
    pub(crate) fn cluster_offset(&self, cluster: u32) -> u64 {
        (u64::from(self.data_start()) + u64::from(cluster - 2) * u64::from(self.sectors_per_cluster))
            * u64::from(SECTOR)
    }
}

/// Largest cluster size (up to 4 KiB) that still leaves enough clusters for FAT32.
pub(crate) fn plan_geometry(size_bytes: u64) -> Option<Geometry> {
    if !(MIN_IMAGE_BYTES..=MAX_IMAGE_BYTES).contains(&size_bytes) {
        return None;
    }
    let total = (size_bytes / u64::from(SECTOR)) as u32;
    for spc in [8u32, 4, 2, 1] {
        let mut fat = 1u32;
        let mut clusters = 0u32;
        for _ in 0..64 {
            if total <= RESERVED + 2 * fat {
                clusters = 0;
                break;
            }
            clusters = (total - RESERVED - 2 * fat) / spc;
            let needed = ((u64::from(clusters) + 2) * 4).div_ceil(u64::from(SECTOR)) as u32;
            if needed <= fat {
                break;
            }
            fat = needed;
        }
        if clusters >= MIN_CLUSTERS {
            return Some(Geometry {
                total_sectors: total,
                sectors_per_cluster: spc,
                fat_sectors: fat,
                clusters,
            });
        }
    }
    None
}

pub(crate) fn boot_sector(g: &Geometry, volume_id: u32) -> Vec<u8> {
    let mut s = vec![0u8; SECTOR as usize];
    s[0] = 0xEB;
    s[1] = 0x58;
    s[2] = 0x90;
    s[3..11].copy_from_slice(b"MSWIN4.1");
    put16(&mut s[11..], SECTOR);
    s[13] = g.sectors_per_cluster as u8;
    put16(&mut s[14..], RESERVED);
    s[16] = 2;
    s[21] = 0xF8;
    put16(&mut s[24..], 63);
    put16(&mut s[26..], 255);
    put32(&mut s[32..], g.total_sectors);
    put32(&mut s[36..], g.fat_sectors);
    put32(&mut s[44..], 2);
    put16(&mut s[48..], 1);
    put16(&mut s[50..], 6);
    s[64] = 0x80;
    s[66] = 0x29;
    put32(&mut s[67..], volume_id);
    s[71..82].copy_from_slice(b"SMOOTHIE   ");
    s[82..90].copy_from_slice(b"FAT32   ");
    s[510] = 0x55;
    s[511] = 0xAA;
    s
}

pub(crate) fn fsinfo_sector(free_clusters: u32, next_free: u32) -> Vec<u8> {
    let mut s = vec![0u8; SECTOR as usize];
    put32(&mut s[0..], 0x4161_5252);
    put32(&mut s[484..], 0x6141_7272);
    put32(&mut s[488..], free_clusters);
    put32(&mut s[492..], next_free);
    s[510] = 0x55;
    s[511] = 0xAA;
    s
}
