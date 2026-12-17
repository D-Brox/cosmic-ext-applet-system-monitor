// SPDX-License-Identifier: GPL-3.0-only

use std::collections::{HashMap, HashSet};
use std::fs::{read_dir, read_link, read_to_string};
use std::path::Path;
use sysinfo::Disks;

use crate::components::temp;

const SYS_BLOCK: &str = "/sys/block"; // Whole disks
const SYS_CLASS_BLOCK: &str = "/sys/class/block"; // Disks and their partitions

#[derive(Debug)]
pub struct Drive {
    /// Kernel name, e.g. `nvme0n1`
    pub name: String,
    /// Model reported by the drive
    pub model: String,
    pub size: u64,
    /// Sum of the used space of fs's attributed to the drive, if mounted
    pub used: Option<u64>,
    pub temp: Option<f32>,
}

/// List physical drives, and get the used space of the filesystems mounted on them.
pub fn drives(disks: &Disks) -> Vec<Drive> {
    let mut used: HashMap<String, u64> = HashMap::new();
    // The same filesystem can be mounted multiple times
    let mut seen = HashSet::new();
    for disk in disks {
        let total = disk.total_space();
        // statvfs failed, or the storage info is not available yet
        if total == 0 {
            continue;
        }
        let Some(block) = block_name(&disk.name().to_string_lossy()) else {
            continue;
        };
        if !seen.insert(block.clone()) {
            continue;
        }
        let fs_used = total.saturating_sub(disk.available_space());
        for parent in physical_parents(&block) {
            *used.entry(parent).or_default() += fs_used;
        }
    }

    let Ok(entries) = read_dir(SYS_BLOCK) else {
        return Vec::new();
    };
    let mut list: Vec<Drive> = entries
        .filter_map(|entry| {
            let name = entry.ok()?.file_name().to_string_lossy().into_owned();
            let path = Path::new(SYS_BLOCK).join(&name);
            // Skip virtual devices: device mapper, software raid, loop, zram, ram disks
            if path.join("dm").exists()
                || has_slaves(&path)
                || ["loop", "zram", "ram"].iter().any(|p| name.starts_with(p))
            {
                return None;
            }
            let sectors: u64 = read_to_string(path.join("size"))
                .ok()?
                .trim()
                .parse()
                .ok()?;
            if sectors == 0 {
                return None;
            }
            let model = read_to_string(path.join("device/model"))
                .map(|m| m.trim().to_string())
                .ok()
                .filter(|m| !m.is_empty())
                .unwrap_or_else(|| name.clone());
            Some(Drive {
                used: used.get(&name).copied(),
                temp: temp::device_temp(&path.join("device")),
                model,
                size: sectors.saturating_mul(512),
                name,
            })
        })
        .collect();
    list.sort_unstable_by(|a, b| a.name.cmp(&b.name));
    list
}

/// Whether a block device is built on top of other devices (dm, md, ...)
fn has_slaves(path: &Path) -> bool {
    read_dir(path.join("slaves")).is_ok_and(|mut entries| entries.next().is_some())
}

/// Maps a /dev path from the mount table to its name in [`SYS_CLASS_BLOCK`].
fn block_name(device: &str) -> Option<String> {
    if let Ok(path) = std::fs::canonicalize(device)
        && let Some(path) = path.to_str()
        && let Some(name) = path.strip_prefix("/dev/")
        && Path::new(SYS_CLASS_BLOCK).join(name).exists()
    {
        return Some(name.to_string());
    }

    // Fallback for sandboxes where the /dev/mapper links are hidden but sysfs is visible
    let mapper = device.strip_prefix("/dev/mapper/")?;
    let entries = read_dir(SYS_BLOCK).ok()?;
    entries.filter_map(Result::ok).find_map(|entry| {
        let name = read_to_string(entry.path().join("dm/name")).ok()?;
        let name = name.trim();
        // `dm/name` is escaped (udev/LVM convention)
        // but the mount source may or may not be
        (name == mapper || name == mapper.replace('-', "--"))
            .then(|| entry.file_name().to_string_lossy().into_owned())
    })
}

/// Follows device mapper slaves and partitions down to the physical drives.
fn physical_parents(block: &str) -> Vec<String> {
    let mut visited = HashSet::new();
    let mut parents = parents_of(block, &mut visited);

    parents.sort_unstable();
    parents.dedup(); // Several paths can lead to the same drive
    parents
}

fn parents_of(block: &str, visited: &mut HashSet<String>) -> Vec<String> {
    if !visited.insert(block.to_string()) {
        return vec![];
    }
    let path = Path::new(SYS_CLASS_BLOCK).join(block);
    match read_dir(path.join("slaves")) {
        Ok(entries) => {
            let slaves: Vec<String> = entries
                .flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect();
            if !slaves.is_empty() {
                return slaves
                    .iter()
                    .flat_map(|slave| parents_of(slave, visited))
                    .collect();
            }
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {} // Nothing is stacked below this device
        Err(_) => return vec![],                                     // Probably unreadable?
    }
    if path.join("partition").exists() {
        // /sys/class/block/nvme0n1p2 -> /sys/devices/.../nvme0n1/nvme0n1p2
        return read_link(&path)
            .ok()
            .and_then(|target| {
                target
                    .parent()?
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
            })
            .map_or_else(Vec::new, |parent| parents_of(&parent, visited));
    }
    vec![block.to_string()]
}
