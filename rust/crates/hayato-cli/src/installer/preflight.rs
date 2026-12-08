//! Pre-flight checks, hardware discovery, target selection, and safety verification.

use std::fs;
use std::path::Path;
use std::process::Command;

use super::deviceinfo::{BootType, DeviceInfo};

/// Verification status for a critical command-line tool.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToolStatus {
    pub name: &'static str,
    pub available: bool,
    pub description: &'static str,
}

/// Candidate internal/external whole block device discovered during preflight.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TargetCandidate {
    pub path: String,
    pub short_name: String,
    pub size_human: String,
    pub model: String,
    pub tran: Option<String>,
    pub removable: bool,
}

/// Collected facts about the running system and candidate target storage.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Preflight {
    pub device_info: DeviceInfo,
    pub soc_model: String,
    pub total_ram: String,
    pub power_source: String,
    pub root_source: String,
    pub target_disk: String,
    pub target_size: String,
    pub candidates: Vec<TargetCandidate>,
    pub is_safe: bool,
    pub refusal_reason: Option<String>,
    pub installed_notice: Option<String>,
    /// True when the running system already has a `hayato_swap` partition or a
    /// `resume=` parameter on `/proc/cmdline`, so hibernate can default ON safely.
    pub hibernate_swap_detected: bool,
    pub tools: Vec<ToolStatus>,
}

const COMMON_TOOLS: &[(&str, &str)] = &[
    ("parted", "GPT table generator"),
    ("mkfs.ext4", "Root partition filesystem (ext4)"),
    ("rsync", "File copy engine"),
    ("blkid", "Block device UUID identification"),
    ("blockdev", "Block device sizing"),
    ("lsblk", "Block device inspection"),
    ("partx", "Kernel partition re-reader"),
    ("udevadm", "Device node synchronization"),
    ("e2fsck", "Filesystem integrity check"),
];

pub fn required_tools_for(boot_type: BootType) -> Vec<(&'static str, &'static str)> {
    let mut list = COMMON_TOOLS.to_vec();
    match boot_type {
        BootType::Depthcharge => {
            list.push(("cgpt", "ChromeOS partition table manager"));
            list.push(("mkfs.ext2", "Boot partition filesystem (ext2)"));
            list.push(("depthchargectl", "ChromeOS kernel FIT builder"));
            list.push(("futility", "ChromeOS vboot signature verifier"));
        }
        BootType::Uefi => {
            list.push(("mkfs.vfat", "EFI System Partition filesystem (FAT32)"));
        }
        BootType::Extlinux => {
            list.push(("mkfs.ext2", "Boot partition filesystem (ext2)"));
        }
    }
    list
}

impl Preflight {
    /// Gather real hardware facts and evaluate safety invariants without hardcoding board names.
    pub fn from_machine() -> Self {
        let device_info = DeviceInfo::load_from_machine();
        let root_source = detect_root_source();
        // C-001: the disks under `/`, `/boot`, `/boot/efi` and `kern_guid`,
        // resolved through sysfs. An unresolvable root makes the run unsafe.
        let running = running_disks();
        let excluded_disks: Vec<String> = running.as_ref().cloned().unwrap_or_default();

        let candidates = discover_candidates(&excluded_disks);
        let env_block = std::env::var("DEVICE_BLOCK")
            .ok()
            .filter(|s| !s.trim().is_empty());

        let target = select_default_target(
            env_block.as_deref(),
            &device_info,
            &candidates,
            &excluded_disks,
        );

        let soc_model = detect_soc_model(&device_info);
        let total_ram = detect_memory();
        let power_source = detect_power();
        let target_size = candidates
            .iter()
            .find(|c| c.path == target)
            .map(|c| c.size_human.clone())
            .unwrap_or_else(|| detect_target_size(&target));

        let safety = match &running {
            Ok(disks) => check_target_against(disks, &target),
            Err(reason) => Err(reason.clone()),
        };
        let (is_safe, refusal_reason) = match safety {
            Ok(()) => (true, None),
            Err(reason) => (false, Some(reason)),
        };

        let installed_notice = detect_installed_marker(Path::new("/"));
        let hibernate_swap_detected = detect_hibernate_swap_ready();

        let tools = required_tools_for(device_info.boot_type)
            .into_iter()
            .map(|(name, desc)| ToolStatus {
                name,
                available: has_binary(name),
                description: desc,
            })
            .collect();

        Self {
            device_info,
            soc_model,
            total_ram,
            power_source,
            root_source,
            target_disk: target,
            target_size,
            candidates,
            is_safe,
            refusal_reason,
            installed_notice,
            hibernate_swap_detected,
            tools,
        }
    }

    /// Machine-readable check summary for `hayato installer --check`.
    pub fn check_summary(&self) -> (bool, String) {
        if !self.is_safe {
            let reason = self
                .refusal_reason
                .as_deref()
                .unwrap_or("Unsafe target disk configuration");
            (
                false,
                format!(
                    "unsafe: boot={} target={} root_source={} ({})",
                    self.device_info.boot_type.as_str(),
                    self.target_disk,
                    self.root_source,
                    reason
                ),
            )
        } else {
            let missing_count = self.tools.iter().filter(|t| !t.available).count();
            let tool_str = if missing_count == 0 {
                "tools=ok".to_string()
            } else {
                format!("tools_missing={missing_count}")
            };
            (
                true,
                format!(
                    "ok: boot={} target={} source={} soc=\"{}\" mem={} power=\"{}\" {}",
                    self.device_info.boot_type.as_str(),
                    self.target_disk,
                    self.root_source,
                    self.soc_model,
                    self.total_ram,
                    self.power_source,
                    tool_str
                ),
            )
        }
    }
}

/// Choose default target disk: `DEVICE_BLOCK` -> `deviceinfo_install_target` hint ->
/// fixed non-USB candidate -> any safe candidate -> `/dev/mmcblk0` test fallback.
pub fn select_default_target(
    env_block: Option<&str>,
    info: &DeviceInfo,
    candidates: &[TargetCandidate],
    excluded_disks: &[String],
) -> String {
    if let Some(explicit) = env_block {
        return explicit.trim().to_string();
    }
    if let Some(ref hint) = info.install_target {
        let hint_short = hint.trim_start_matches("/dev/");
        if candidates.iter().any(|c| c.path == *hint)
            || (candidates.is_empty() && !excluded_disks.iter().any(|d| d == hint_short))
        {
            return hint.clone();
        }
    }
    if let Some(fixed) = candidates
        .iter()
        .find(|c| !c.removable && c.tran.as_deref() != Some("usb"))
    {
        return fixed.path.clone();
    }
    if let Some(first) = candidates.first() {
        return first.path.clone();
    }
    info.install_target
        .clone()
        .unwrap_or_else(|| "/dev/mmcblk0".to_string())
}

/// Pseudo, SPI flash, and eMMC hardware-boot disks that must never be offered.
pub fn is_excluded_disk(name: &str) -> bool {
    name.starts_with("mtd")
        || name.contains("boot0")
        || name.contains("boot1")
        || name.contains("rpmb")
        || name.starts_with("zram")
        || name.starts_with("loop")
        || name.starts_with("dm-")
        || name.starts_with("md")
        || name.starts_with("ram")
        || name.starts_with("sr")
        || name.starts_with("nbd")
        || name.starts_with("rbd")
        || name.starts_with("fd")
}

/// Parse `lsblk -dnro NAME,TYPE,SIZE,MODEL,TRAN,RM` output into candidate whole disks.
pub fn parse_lsblk_candidates(listing: &str, excluded_disks: &[String]) -> Vec<TargetCandidate> {
    let mut out = Vec::new();
    for line in listing.lines() {
        let mut fields = line.split_whitespace();
        let Some(name) = fields.next() else { continue };
        let Some(kind) = fields.next() else { continue };
        if kind != "disk" || is_excluded_disk(name) || excluded_disks.iter().any(|d| d == name) {
            continue;
        }
        let rest: Vec<&str> = fields.collect();
        if rest.is_empty() {
            continue;
        }
        let rm = rest.last().copied().unwrap_or("0") == "1";
        let before_rm = &rest[..rest.len().saturating_sub(1)];
        let (size, model, tran) = match before_rm {
            [] => (String::new(), "unknown".to_string(), None),
            [sz] => ((*sz).replace("\\x20", " "), "unknown".to_string(), None),
            [sz, body @ ..] => {
                let maybe_tran = body.last().copied();
                let is_tran = matches!(
                    maybe_tran,
                    Some(
                        "usb" | "mmc" | "nvme" | "sata" | "ata" | "scsi" | "virtio" | "sas" | "spi"
                    )
                );
                let tran = is_tran.then(|| maybe_tran.unwrap().to_string());
                let model_slice = &body[..body.len() - usize::from(is_tran)];
                let model = if model_slice.is_empty() {
                    "unknown".to_string()
                } else {
                    model_slice.join(" ").replace("\\x20", " ")
                };
                ((*sz).replace("\\x20", " "), model, tran)
            }
        };

        out.push(TargetCandidate {
            path: format!("/dev/{name}"),
            short_name: name.to_string(),
            size_human: size,
            model,
            tran,
            removable: rm,
        });
    }
    out
}

fn discover_candidates(excluded_disks: &[String]) -> Vec<TargetCandidate> {
    let Ok(out) = Command::new("lsblk")
        .args(["-dnro", "NAME,TYPE,SIZE,MODEL,TRAN,RM"])
        .output()
    else {
        return Vec::new();
    };
    if !out.status.success() {
        return Vec::new();
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let mut parsed = parse_lsblk_candidates(&text, excluded_disks);
    for c in &mut parsed {
        let dev_rm_path = format!("/sys/block/{}/device/removable", c.short_name);
        if let Ok(state) = fs::read_to_string(&dev_rm_path) {
            if state.trim() == "removable" {
                c.removable = true;
            }
        }
    }
    parsed
}

/// One line of `/proc/self/mountinfo`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MountEntry {
    /// `major:minor` of the filesystem's device (major 0 is an anonymous device:
    /// overlay, tmpfs, btrfs subvolume, ...).
    pub dev: (u32, u32),
    pub mount_point: String,
    pub fstype: String,
    pub source: String,
    pub super_opts: String,
}

/// Undo the kernel's octal escapes (`\040` for a space) in mountinfo fields.
fn unescape_mount_field(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\\'
            && i + 3 < bytes.len()
            && bytes[i + 1..i + 4]
                .iter()
                .all(|b| (b'0'..=b'7').contains(b))
        {
            let v = u16::from(bytes[i + 1] - b'0') * 64
                + u16::from(bytes[i + 2] - b'0') * 8
                + u16::from(bytes[i + 3] - b'0');
            out.push((v & 0xff) as u8);
            i += 4;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Parse `/proc/self/mountinfo`. Malformed lines are skipped.
pub fn parse_mountinfo(text: &str) -> Vec<MountEntry> {
    let mut out = Vec::new();
    for line in text.lines() {
        let Some((left, right)) = line.split_once(" - ") else {
            continue;
        };
        let lf: Vec<&str> = left.split_whitespace().collect();
        let rf: Vec<&str> = right.split_whitespace().collect();
        if lf.len() < 5 || rf.len() < 2 {
            continue;
        }
        let Some((maj, min)) = lf[2].split_once(':') else {
            continue;
        };
        let (Ok(maj), Ok(min)) = (maj.parse::<u32>(), min.parse::<u32>()) else {
            continue;
        };
        out.push(MountEntry {
            dev: (maj, min),
            mount_point: unescape_mount_field(lf[4]),
            fstype: rf[0].to_string(),
            source: unescape_mount_field(rf[1]),
            super_opts: rf.get(2).copied().unwrap_or("").to_string(),
        });
    }
    out
}

/// The mount that holds `path`: the longest mount point that is a prefix of it,
/// and of equal ones the last (a later mount shadows an earlier one).
pub fn mount_for_path<'a>(entries: &'a [MountEntry], path: &str) -> Option<&'a MountEntry> {
    let mut best: Option<&MountEntry> = None;
    for e in entries {
        let mp = e.mount_point.as_str();
        let holds = mp == "/"
            || path == mp
            || (path.starts_with(mp) && path.as_bytes().get(mp.len()) == Some(&b'/'));
        if !holds {
            continue;
        }
        if best.is_none_or(|b| mp.len() >= b.mount_point.len()) {
            best = Some(e);
        }
    }
    best
}

/// Split a Linux `dev_t` into `(major, minor)` (glibc encoding).
pub fn split_dev_t(dev: u64) -> (u32, u32) {
    let major = ((dev >> 8) & 0xfff) | ((dev >> 32) & !0xfff);
    let minor = (dev & 0xff) | ((dev >> 12) & !0xff);
    (major as u32, minor as u32)
}

/// `(major, minor)` of a block device node, or `None` when `path` is not one.
pub fn block_dev_of(path: &str) -> Option<(u32, u32)> {
    use std::os::unix::fs::{FileTypeExt, MetadataExt};
    let meta = fs::metadata(path).ok()?;
    if !meta.file_type().is_block_device() {
        return None;
    }
    Some(split_dev_t(meta.rdev()))
}

const MAX_RESOLVE_DEPTH: usize = 16;

/// Resolves a mount or a block device to the physical whole disks under it,
/// through partitions, device-mapper, md RAID and loop devices, using sysfs.
/// Every step that cannot be resolved is an error: callers fail closed.
pub struct BlockResolver<'a> {
    /// `/sys` in production, a fake tree in tests.
    pub sys_root: &'a Path,
    pub mounts: &'a [MountEntry],
    /// Block device numbers of a mount source path (`stat` in production).
    pub source_dev: &'a dyn Fn(&str) -> Option<(u32, u32)>,
}

impl BlockResolver<'_> {
    /// Physical disks under the mount that holds `path`.
    pub fn disks_for_path(&self, path: &str) -> Result<Vec<String>, String> {
        self.path_disks(path, 0)
    }

    /// Physical disks under block device `major:minor`.
    pub fn disks_for_dev(&self, dev: (u32, u32)) -> Result<Vec<String>, String> {
        self.dev_disks(dev, 0)
    }

    fn path_disks(&self, path: &str, depth: usize) -> Result<Vec<String>, String> {
        let entry =
            mount_for_path(self.mounts, path).ok_or_else(|| format!("no mount holds {path}"))?;
        self.entry_disks(entry, depth)
    }

    fn entry_disks(&self, e: &MountEntry, depth: usize) -> Result<Vec<String>, String> {
        if depth > MAX_RESOLVE_DEPTH {
            return Err(format!("{} nests too deeply to resolve", e.mount_point));
        }
        if e.dev.0 != 0 {
            return self.dev_disks(e.dev, depth + 1);
        }
        if e.fstype == "overlay" {
            let mut layers = Vec::new();
            for opt in e.super_opts.split(',') {
                if let Some(v) = opt.strip_prefix("lowerdir=") {
                    layers.extend(v.split(':').filter(|s| !s.is_empty()).map(str::to_string));
                } else if let Some(v) = opt.strip_prefix("upperdir=") {
                    layers.push(v.to_string());
                }
            }
            if layers.is_empty() {
                return Err(format!(
                    "overlay on {} has no lower directory to resolve",
                    e.mount_point
                ));
            }
            let mut disks = Vec::new();
            for layer in layers {
                let holder = mount_for_path(self.mounts, &layer)
                    .ok_or_else(|| format!("no mount holds overlay layer {layer}"))?;
                // A RAM-backed layer (the usual live `upperdir`) holds no disk.
                if matches!(holder.fstype.as_str(), "tmpfs" | "ramfs") {
                    continue;
                }
                if holder.mount_point == e.mount_point && holder.dev == e.dev {
                    return Err(format!(
                        "overlay layer {layer} on {} is not visible from this namespace",
                        e.mount_point
                    ));
                }
                for d in self.entry_disks(holder, depth + 1)? {
                    if !disks.contains(&d) {
                        disks.push(d);
                    }
                }
            }
            if disks.is_empty() {
                return Err(format!(
                    "overlay on {} has no disk-backed layer",
                    e.mount_point
                ));
            }
            return Ok(disks);
        }
        if let Some(dev) = (self.source_dev)(&e.source) {
            return self.dev_disks(dev, depth + 1);
        }
        Err(format!(
            "cannot resolve the device behind {} ({} from {})",
            e.mount_point, e.fstype, e.source
        ))
    }

    fn dev_disks(&self, dev: (u32, u32), depth: usize) -> Result<Vec<String>, String> {
        let (maj, min) = dev;
        let link = self.sys_root.join(format!("dev/block/{maj}:{min}"));
        let node = fs::canonicalize(&link)
            .map_err(|e| format!("cannot resolve block device {maj}:{min} in sysfs: {e}"))?;
        self.node_disks(&node, depth)
    }

    fn node_disks(&self, node: &Path, depth: usize) -> Result<Vec<String>, String> {
        if depth > MAX_RESOLVE_DEPTH {
            return Err(format!("{} nests too deeply to resolve", node.display()));
        }
        let disk_dir = if node.join("partition").exists() {
            node.parent()
                .ok_or_else(|| format!("partition {} has no parent disk", node.display()))?
                .to_path_buf()
        } else {
            node.to_path_buf()
        };
        let disk_name = disk_dir
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .ok_or_else(|| format!("unnamed block node {}", disk_dir.display()))?;

        let mut slaves: Vec<String> = fs::read_dir(disk_dir.join("slaves"))
            .map(|rd| {
                rd.flatten()
                    .map(|e| e.file_name().to_string_lossy().into_owned())
                    .collect()
            })
            .unwrap_or_default();
        slaves.sort();
        if !slaves.is_empty() {
            let mut disks = Vec::new();
            for s in slaves {
                let snode = fs::canonicalize(self.sys_root.join("class/block").join(&s))
                    .map_err(|e| format!("cannot resolve {s} under {disk_name}: {e}"))?;
                for d in self.node_disks(&snode, depth + 1)? {
                    if !disks.contains(&d) {
                        disks.push(d);
                    }
                }
            }
            return Ok(disks);
        }

        if disk_name.starts_with("loop") {
            let backing = fs::read_to_string(disk_dir.join("loop/backing_file"))
                .map_err(|e| format!("{disk_name} has no readable backing file: {e}"))?;
            let backing = backing.trim();
            if backing.is_empty() || backing.ends_with("(deleted)") || !backing.starts_with('/') {
                return Err(format!(
                    "{disk_name} backing file {backing:?} cannot be resolved"
                ));
            }
            return self.path_disks(backing, depth + 1);
        }
        if disk_name.starts_with("dm-") || disk_name.starts_with("md") {
            return Err(format!("{disk_name} lists no underlying devices"));
        }
        Ok(vec![disk_name])
    }
}

/// Short kernel name of `target` as a whole disk (`/dev/disk/by-id/...` and
/// other links resolve). A partition, a virtual device or a missing node is an error.
pub fn target_disk_name(
    sys_root: &Path,
    dev: Option<(u32, u32)>,
    target: &str,
) -> Result<String, String> {
    let dev = dev.ok_or_else(|| format!("{target} is not a block device"))?;
    let link = sys_root
        .join("dev/block")
        .join(format!("{}:{}", dev.0, dev.1));
    let node =
        fs::canonicalize(&link).map_err(|e| format!("cannot resolve {target} in sysfs: {e}"))?;
    if node.join("partition").exists() {
        return Err(format!(
            "{target} is a partition; choose the whole disk it belongs to"
        ));
    }
    let name = node
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .ok_or_else(|| format!("cannot name {target}"))?;
    if is_excluded_disk(&name) {
        return Err(format!("{target} ({name}) is not an installable disk"));
    }
    Ok(name)
}

/// Pure comparison: refuse when the target is one of the disks the running
/// system uses, and refuse when that set is empty (nothing was resolved).
pub fn check_disk_safety(
    running_disks: &[String],
    target_name: &str,
    target: &str,
) -> Result<(), String> {
    if running_disks.is_empty() {
        return Err(
            "Cannot determine which disk the running system uses; refusing to install".to_string(),
        );
    }
    if running_disks.iter().any(|d| d == target_name) {
        return Err(format!(
            "System is already booted from target disk ({target}). Boot from external USB or microSD media to install."
        ));
    }
    Ok(())
}

/// Disks the running system uses: `/`, `/boot`, `/boot/efi` when mounted, and
/// the depthcharge kernel partition (`kern_guid=`). An unresolvable `/` (or a
/// mounted `/boot`/`/boot/efi`) is an error, so the installer fails closed.
pub fn running_disks() -> Result<Vec<String>, String> {
    let text = fs::read_to_string("/proc/self/mountinfo")
        .map_err(|e| format!("Cannot read /proc/self/mountinfo ({e}); refusing to install"))?;
    let mounts = parse_mountinfo(&text);
    let resolver = BlockResolver {
        sys_root: Path::new("/sys"),
        mounts: &mounts,
        source_dev: &block_dev_of,
    };
    running_disks_with(&resolver, running_kern_guid_partition().as_deref())
}

/// [`running_disks`] over an injected resolver (tests use a fake sysfs).
pub fn running_disks_with(
    resolver: &BlockResolver<'_>,
    kern_part: Option<&str>,
) -> Result<Vec<String>, String> {
    let mut disks = resolver
        .disks_for_path("/")
        .map_err(|e| refusal("the running root disk", e))?;
    for mp in ["/boot", "/boot/efi"] {
        if resolver.mounts.iter().any(|m| m.mount_point == mp) {
            let more = resolver.disks_for_path(mp).map_err(|e| refusal(mp, e))?;
            merge_disks(&mut disks, more);
        }
    }
    if let Some(part) = kern_part {
        let more = (resolver.source_dev)(part)
            .ok_or_else(|| format!("{part} is not a block device"))
            .and_then(|dev| resolver.disks_for_dev(dev))
            .map_err(|e| refusal("the running kernel partition", e))?;
        merge_disks(&mut disks, more);
    }
    if disks.is_empty() {
        return Err("The running root resolves to no disk; refusing to install".to_string());
    }
    Ok(disks)
}

fn refusal(what: &str, e: String) -> String {
    format!("Cannot resolve {what} ({e}); refusing to install")
}

fn merge_disks(into: &mut Vec<String>, more: Vec<String>) {
    for d in more {
        if !into.contains(&d) {
            into.push(d);
        }
    }
}

/// The partition the depthcharge kernel was loaded from (`kern_guid=`), if any.
fn running_kern_guid_partition() -> Option<String> {
    let cmdline = fs::read_to_string("/proc/cmdline").ok()?;
    let guid = cmdline
        .split_whitespace()
        .find_map(|tok| tok.strip_prefix("kern_guid="))?;
    let out = Command::new("findfs")
        .arg(format!("PARTUUID={guid}"))
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let part = String::from_utf8_lossy(&out.stdout).trim().to_string();
    (!part.is_empty()).then_some(part)
}

fn has_binary(name: &str) -> bool {
    let path =
        std::env::var("PATH").unwrap_or_else(|_| "/usr/sbin:/usr/bin:/sbin:/bin".to_string());
    for dir in path.split(':') {
        if Path::new(dir).join(name).is_file() {
            return true;
        }
    }
    false
}

fn detect_mount_source(mountpoint: &str) -> Option<String> {
    if let Ok(output) = Command::new("findmnt")
        .args(["-n", "-o", "SOURCE", mountpoint])
        .output()
    {
        if output.status.success() {
            let text = String::from_utf8_lossy(&output.stdout).trim().to_string();
            if !text.is_empty() {
                return Some(text);
            }
        }
    }
    None
}

fn detect_root_source() -> String {
    if let Some(src) = detect_mount_source("/") {
        return src;
    }
    if let Ok(contents) = fs::read_to_string("/proc/mounts") {
        for line in contents.lines() {
            let mut fields = line.split_whitespace();
            if let (Some(dev), Some(target)) = (fields.next(), fields.next()) {
                if target == "/" {
                    return dev.to_string();
                }
            }
        }
    }
    "unknown".to_string()
}

fn detect_installed_marker(root: &Path) -> Option<String> {
    let marker_path = root.join("etc/hayato/installation");
    let raw = fs::read_to_string(&marker_path).ok()?;
    let val: serde_json::Value = serde_json::from_str(&raw).ok()?;
    let target = val.get("target")?.as_str()?;
    Some(format!("Existing installation record for {target}"))
}

fn format_dt_compatible(comp: &[u8]) -> Option<String> {
    let strings: Vec<&str> = comp
        .split(|&b| b == 0)
        .filter_map(|s| std::str::from_utf8(s).ok())
        .filter(|s| !s.is_empty())
        .collect();
    let first = strings.first()?;
    if strings
        .iter()
        .any(|s| s.contains("asurada") || s.contains("hayato") || *s == "mediatek,mt8192")
    {
        Some("Google Hayato (MediaTek MT8192)".to_string())
    } else if strings.iter().any(|s| {
        s.contains("kukui")
            || s.contains("krane")
            || s.contains("jacuzzi")
            || *s == "mediatek,mt8183"
    }) {
        Some("Google Kukui (MediaTek MT8183)".to_string())
    } else {
        Some((*first).to_string())
    }
}

fn detect_soc_model(info: &DeviceInfo) -> String {
    if let Ok(model) = fs::read_to_string("/proc/device-tree/model") {
        let trimmed = model.trim_matches('\0').trim();
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
    }

    if let Ok(comp) = fs::read("/proc/device-tree/compatible")
        && let Some(resolved) = format_dt_compatible(&comp)
    {
        return resolved;
    }

    // DMI SMBIOS fallback for ARM64/x86_64 ACPI UEFI laptops and VMs.
    let vendor = fs::read_to_string("/sys/class/dmi/id/sys_vendor")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let product = fs::read_to_string("/sys/class/dmi/id/product_name")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    match (vendor, product) {
        (Some(v), Some(p)) => {
            if p.to_ascii_lowercase().starts_with(&v.to_ascii_lowercase()) {
                return p;
            }
            return format!("{v} {p}");
        }
        (Some(v), None) => return v,
        (None, Some(p)) => return p,
        (None, None) => {}
    }

    if let Ok(cpuinfo) = fs::read_to_string("/proc/cpuinfo") {
        for line in cpuinfo.lines() {
            if let Some(model) = line.strip_prefix("Model\t: ") {
                return model.trim().to_string();
            }
            if let Some(hardware) = line.strip_prefix("Hardware\t: ") {
                return hardware.trim().to_string();
            }
        }
    }

    info.name.clone()
}

fn detect_memory() -> String {
    if let Ok(meminfo) = fs::read_to_string("/proc/meminfo") {
        for line in meminfo.lines() {
            if let Some(rest) = line.strip_prefix("MemTotal:") {
                let kb_str: String = rest.chars().filter(|c| c.is_ascii_digit()).collect();
                if let Ok(kb) = kb_str.parse::<u64>() {
                    let gib = kb as f64 / (1024.0 * 1024.0);
                    return format!("{gib:.1} GiB");
                }
            }
        }
    }
    "4.0 GiB".to_string()
}

/// Enforce the safety invariant across `/`, `/boot`, `/boot/efi`, and `kern_guid`
/// for `target_disk`. Fails closed: an unresolvable running root or target refuses.
pub fn check_machine_safety(target_disk: &str) -> Result<(), String> {
    let running = running_disks()?;
    check_target_against(&running, target_disk)
}

/// Resolve `target_disk` to a whole disk and compare it with `running`.
pub fn check_target_against(running: &[String], target_disk: &str) -> Result<(), String> {
    let target = target_disk.trim();
    let name = target_disk_name(Path::new("/sys"), block_dev_of(target), target)?;
    check_disk_safety(running, &name, target)
}

fn detect_power() -> String {
    detect_power_from(Path::new("/sys/class/power_supply"))
}

fn detect_power_from(power_path: &Path) -> String {
    if power_path.is_dir() {
        let mut ac_online = false;
        let mut bat_capacity = None;

        if let Ok(entries) = fs::read_dir(power_path) {
            for entry in entries.flatten() {
                let path = entry.path();
                let name = path.file_name().unwrap_or_default().to_string_lossy();
                let supply_type = fs::read_to_string(path.join("type"))
                    .ok()
                    .map(|s| s.trim().to_string())
                    .unwrap_or_default();
                let is_mains = matches!(supply_type.as_str(), "Mains" | "USB")
                    || (supply_type.is_empty()
                        && (name.starts_with("AC")
                            || name.starts_with("ADP")
                            || name.contains("mains")));
                let is_battery =
                    supply_type == "Battery" || (supply_type.is_empty() && name.starts_with("BAT"));

                if is_mains {
                    if let Ok(online) = fs::read_to_string(path.join("online"))
                        && online.trim() == "1"
                    {
                        ac_online = true;
                    }
                } else if is_battery {
                    let is_peripheral = fs::read_to_string(path.join("scope"))
                        .ok()
                        .is_some_and(|s| s.trim().eq_ignore_ascii_case("device"));
                    if is_peripheral {
                        continue;
                    }
                    if let Ok(cap) = fs::read_to_string(path.join("capacity"))
                        && let Ok(percent) = cap.trim().parse::<u8>()
                    {
                        bat_capacity = Some(percent);
                    }
                }
            }
        }

        if ac_online {
            if let Some(cap) = bat_capacity {
                return format!("AC connected · Battery {cap}%");
            }
            return "AC connected".to_string();
        } else if let Some(cap) = bat_capacity {
            return format!("Battery {cap}% (unplugged)");
        }
    }
    "External Power".to_string()
}

fn detect_target_size(target: &str) -> String {
    if let Ok(output) = Command::new("blockdev")
        .args(["--getsize64", target])
        .output()
    {
        if output.status.success() {
            let bytes_str = String::from_utf8_lossy(&output.stdout).trim().to_string();
            if let Ok(bytes) = bytes_str.parse::<u64>() {
                let gib = bytes as f64 / (1024.0 * 1024.0 * 1024.0);
                return format!("{gib:.1} GiB");
            }
        }
    }
    "Unknown capacity".to_string()
}

/// True when the running system already has a `hayato_swap` partition or carries
/// a `resume=` parameter on `/proc/cmdline`, meaning enabling hibernation in the
/// installed bootloader will not introduce a 30s initramfs boot wait.
fn detect_hibernate_swap_ready() -> bool {
    if let Ok(cmdline) = fs::read_to_string("/proc/cmdline")
        && cmdline.split_whitespace().any(|t| t.starts_with("resume="))
    {
        return true;
    }
    if let Ok(out) = Command::new("blkid").args(["-L", "hayato_swap"]).output()
        && out.status.success()
        && !String::from_utf8_lossy(&out.stdout).trim().is_empty()
    {
        return true;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A fake `/sys`: `devices/.../block/<disk>[/<part>]`, `dev/block/M:m` and
    /// `class/block/<name>` links, like the kernel lays them out.
    struct FakeSys {
        dir: tempfile::TempDir,
    }

    impl FakeSys {
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            for sub in ["dev/block", "class/block", "devices/virtual/block"] {
                fs::create_dir_all(dir.path().join(sub)).unwrap();
            }
            Self { dir }
        }

        fn root(&self) -> &Path {
            self.dir.path()
        }

        fn link(&self, node: &Path, name: &str, dev: (u32, u32)) {
            std::os::unix::fs::symlink(
                node,
                self.root().join(format!("dev/block/{}:{}", dev.0, dev.1)),
            )
            .unwrap();
            std::os::unix::fs::symlink(node, self.root().join("class/block").join(name)).unwrap();
        }

        /// A physical disk with partitions `(name, minor)`.
        fn disk(&self, name: &str, major: u32, minor: u32, parts: &[(&str, u32)]) {
            let node = self.root().join("devices/platform/ctl/block").join(name);
            fs::create_dir_all(&node).unwrap();
            self.link(&node, name, (major, minor));
            for (pname, pminor) in parts {
                let pnode = node.join(pname);
                fs::create_dir_all(&pnode).unwrap();
                fs::write(pnode.join("partition"), "1\n").unwrap();
                self.link(&pnode, pname, (major, *pminor));
            }
        }

        /// A virtual block device (dm, md, loop) stacked on `slaves`.
        fn virt(&self, name: &str, dev: (u32, u32), slaves: &[&str]) -> std::path::PathBuf {
            let node = self.root().join("devices/virtual/block").join(name);
            fs::create_dir_all(node.join("slaves")).unwrap();
            for s in slaves {
                fs::write(node.join("slaves").join(s), "").unwrap();
            }
            self.link(&node, name, dev);
            node
        }
    }

    fn mi(dev: &str, mp: &str, fstype: &str, source: &str, opts: &str) -> String {
        format!("30 1 {dev} / {mp} rw,relatime shared:1 - {fstype} {source} {opts}\n")
    }

    fn resolve(sys: &FakeSys, mountinfo: &str, kern: Option<&str>) -> Result<Vec<String>, String> {
        let mounts = parse_mountinfo(mountinfo);
        let source_dev = |s: &str| match s {
            "/dev/mmcblk0p1" => Some((179, 1)),
            _ => None,
        };
        let r = BlockResolver {
            sys_root: sys.root(),
            mounts: &mounts,
            source_dev: &source_dev,
        };
        running_disks_with(&r, kern)
    }

    #[test]
    fn parses_mountinfo_with_optional_fields_and_escapes() {
        let text = "26 1 179:3 / / rw,relatime shared:1 master:2 - ext4 /dev/root rw\n\
                    40 26 8:1 / /media/My\\040Disk rw - vfat /dev/sda1 rw,fmask=0022\n\
                    garbage line\n";
        let m = parse_mountinfo(text);
        assert_eq!(m.len(), 2);
        assert_eq!(m[0].dev, (179, 3));
        assert_eq!(m[0].source, "/dev/root");
        assert_eq!(m[1].mount_point, "/media/My Disk");
        assert_eq!(m[1].super_opts, "rw,fmask=0022");
    }

    #[test]
    fn mount_for_path_takes_the_longest_prefix_and_the_last_duplicate() {
        let text = format!(
            "{}{}{}",
            mi("179:3", "/", "ext4", "/dev/root", "rw"),
            mi("179:2", "/boot", "ext2", "/dev/mmcblk0p2", "rw"),
            mi("8:1", "/", "ext4", "/dev/sda1", "rw"),
        );
        let m = parse_mountinfo(&text);
        assert_eq!(mount_for_path(&m, "/boot/x").unwrap().dev, (179, 2));
        assert_eq!(mount_for_path(&m, "/bootx").unwrap().dev, (8, 1));
        assert_eq!(mount_for_path(&m, "/").unwrap().dev, (8, 1));
    }

    #[test]
    fn splits_dev_t_like_glibc() {
        assert_eq!(split_dev_t((179 << 8) | 3), (179, 3));
        assert_eq!(split_dev_t((259 << 8) | 2), (259, 2));
        // Large minors spill into bits 20..
        let dev: u64 = (8 << 8) | (300 & 0xff) | ((300 & !0xff) << 12);
        assert_eq!(split_dev_t(dev), (8, 300));
    }

    #[test]
    fn root_on_partition_resolves_whatever_the_source_is_named() {
        let sys = FakeSys::new();
        sys.disk("mmcblk0", 179, 0, &[("mmcblk0p3", 3)]);
        sys.disk("mmcblk1", 179, 32, &[("mmcblk1p1", 33)]);
        for source in [
            "/dev/root",
            "/dev/disk/by-uuid/1234",
            "/dev/mmcblk0p3",
            "unknown",
        ] {
            let disks = resolve(&sys, &mi("179:3", "/", "ext4", source, "rw"), None).unwrap();
            assert_eq!(disks, vec!["mmcblk0".to_string()], "source {source}");
            assert!(check_disk_safety(&disks, "mmcblk0", "/dev/mmcblk0").is_err());
            assert!(check_disk_safety(&disks, "mmcblk1", "/dev/mmcblk1").is_ok());
        }
    }

    #[test]
    fn root_on_device_mapper_resolves_to_the_physical_disk() {
        let sys = FakeSys::new();
        sys.disk("nvme0n1", 259, 0, &[("nvme0n1p2", 2)]);
        sys.virt("dm-0", (252, 0), &["nvme0n1p2"]);
        let text = mi("252:0", "/", "ext4", "/dev/mapper/root", "rw");
        let disks = resolve(&sys, &text, None).unwrap();
        assert_eq!(disks, vec!["nvme0n1".to_string()]);
    }

    #[test]
    fn root_on_md_raid_resolves_to_every_member_disk() {
        let sys = FakeSys::new();
        sys.disk("sda", 8, 0, &[("sda1", 1)]);
        sys.disk("sdb", 8, 16, &[("sdb1", 17)]);
        sys.virt("md0", (9, 0), &["sda1", "sdb1"]);
        let disks = resolve(&sys, &mi("9:0", "/", "ext4", "/dev/md0", "rw"), None).unwrap();
        assert_eq!(disks, vec!["sda".to_string(), "sdb".to_string()]);
    }

    #[test]
    fn root_on_loop_resolves_through_the_backing_file() {
        let sys = FakeSys::new();
        sys.disk("sda", 8, 0, &[("sda1", 1)]);
        let node = sys.virt("loop0", (7, 0), &[]);
        fs::create_dir_all(node.join("loop")).unwrap();
        fs::write(node.join("loop/backing_file"), "/run/live/medium/fs.img\n").unwrap();
        let text = format!(
            "{}{}",
            mi("8:1", "/run/live/medium", "vfat", "/dev/sda1", "ro"),
            mi("7:0", "/", "ext4", "/dev/loop0", "rw"),
        );
        assert_eq!(resolve(&sys, &text, None).unwrap(), vec!["sda".to_string()]);

        fs::write(
            node.join("loop/backing_file"),
            "/run/live/medium/fs.img (deleted)\n",
        )
        .unwrap();
        assert!(resolve(&sys, &text, None).is_err());
    }

    #[test]
    fn overlay_root_resolves_its_disk_layer_and_skips_ram_layers() {
        let sys = FakeSys::new();
        sys.disk("mmcblk1", 179, 32, &[("mmcblk1p3", 35)]);
        let text = format!(
            "{}{}{}",
            mi("179:35", "/run/live/rootfs", "ext4", "/dev/mmcblk1p3", "ro"),
            mi("0:31", "/run/live/cow", "tmpfs", "tmpfs", "rw"),
            mi(
                "0:32",
                "/",
                "overlay",
                "overlay",
                "rw,lowerdir=/run/live/rootfs,upperdir=/run/live/cow/upper,workdir=/run/live/cow/work"
            ),
        );
        assert_eq!(
            resolve(&sys, &text, None).unwrap(),
            vec!["mmcblk1".to_string()]
        );
    }

    #[test]
    fn unresolvable_roots_fail_closed() {
        let sys = FakeSys::new();
        sys.disk("mmcblk0", 179, 0, &[("mmcblk0p3", 3)]);
        // No root entry at all (the old "unknown").
        assert!(resolve(&sys, "", None).is_err());
        // Overlay whose lower directory is not visible here.
        let hidden = mi(
            "0:32",
            "/",
            "overlay",
            "overlay",
            "rw,lowerdir=/gone,upperdir=/gone2",
        );
        assert!(resolve(&sys, &hidden, None).is_err());
        // Overlay with only RAM layers.
        let ram = format!(
            "{}{}",
            mi("0:31", "/run/cow", "tmpfs", "tmpfs", "rw"),
            mi(
                "0:32",
                "/",
                "overlay",
                "overlay",
                "rw,lowerdir=/run/cow/l,upperdir=/run/cow/u"
            ),
        );
        assert!(resolve(&sys, &ram, None).is_err());
        // Anonymous device (btrfs, tmpfs) whose source is no block device.
        assert!(resolve(&sys, &mi("0:25", "/", "btrfs", "/dev/root", "rw"), None).is_err());
        // A device number sysfs does not know.
        assert!(resolve(&sys, &mi("8:5", "/", "ext4", "/dev/sda5", "rw"), None).is_err());
        // dm with no slaves.
        sys.virt("dm-1", (252, 1), &[]);
        assert!(resolve(&sys, &mi("252:1", "/", "ext4", "/dev/mapper/x", "rw"), None).is_err());
        // The comparison itself refuses an empty set.
        assert!(check_disk_safety(&[], "mmcblk0", "/dev/mmcblk0").is_err());
    }

    #[test]
    fn boot_mounts_and_the_kernel_partition_join_the_running_set() {
        let sys = FakeSys::new();
        sys.disk("mmcblk0", 179, 0, &[("mmcblk0p1", 1), ("mmcblk0p3", 3)]);
        sys.disk("sda", 8, 0, &[("sda1", 1), ("sda2", 2)]);
        let text = format!(
            "{}{}",
            mi("8:2", "/", "ext4", "/dev/sda2", "rw"),
            mi("8:1", "/boot", "ext2", "/dev/sda1", "rw"),
        );
        assert_eq!(resolve(&sys, &text, None).unwrap(), vec!["sda".to_string()]);
        let with_kern = resolve(&sys, &text, Some("/dev/mmcblk0p1")).unwrap();
        assert_eq!(with_kern, vec!["sda".to_string(), "mmcblk0".to_string()]);
        assert!(resolve(&sys, &text, Some("/dev/nope")).is_err());

        let bad_boot = format!(
            "{}{}",
            mi("8:2", "/", "ext4", "/dev/sda2", "rw"),
            mi("0:40", "/boot/efi", "vfat", "/dev/gone", "rw"),
        );
        assert!(resolve(&sys, &bad_boot, None).is_err());
    }

    #[test]
    fn targets_must_be_whole_installable_disks() {
        let sys = FakeSys::new();
        sys.disk("mmcblk0", 179, 0, &[("mmcblk0p3", 3)]);
        sys.virt("dm-0", (252, 0), &["mmcblk0p3"]);
        assert_eq!(
            target_disk_name(sys.root(), Some((179, 0)), "/dev/disk/by-id/emmc").unwrap(),
            "mmcblk0"
        );
        assert!(target_disk_name(sys.root(), Some((179, 3)), "/dev/mmcblk0p3").is_err());
        assert!(target_disk_name(sys.root(), Some((252, 0)), "/dev/dm-0").is_err());
        // The `/dev/mmcblk0` fallback on a machine without that node.
        assert!(target_disk_name(sys.root(), None, "/dev/mmcblk0").is_err());
        assert!(target_disk_name(sys.root(), Some((8, 0)), "/dev/sda").is_err());
    }

    #[test]
    fn excludes_spi_hardware_boot_and_running_disks() {
        let lsblk = "\
mtdblock0 disk 8M  spi 0
mmcblk0boot0 disk 4M  mmc 0
mmcblk0rpmb disk 4M  mmc 0
mmcblk0 disk 58.2G eMMC\\x20Card mmc 0
mmcblk1 disk 29.7G SD\\x20Card mmc 0
nvme0n1 disk 476.9G Samsung\\x20PM9B1 nvme 0
sda disk 14.9G USB\\x20Flash usb 1
zram0 disk 1.9G   0
";
        let excluded = vec!["mmcblk1".to_string()];
        let cands = parse_lsblk_candidates(lsblk, &excluded);
        let paths: Vec<&str> = cands.iter().map(|c| c.path.as_str()).collect();
        assert_eq!(paths, vec!["/dev/mmcblk0", "/dev/nvme0n1", "/dev/sda"]);
        assert_eq!(cands[1].model, "Samsung PM9B1");
        assert!(!cands[1].removable);
        assert!(cands[2].removable);
    }

    #[test]
    fn default_target_prefers_hint_then_fixed_disk() {
        let mut info = DeviceInfo::default();
        let hayato_cands = vec![TargetCandidate {
            path: "/dev/mmcblk0".into(),
            short_name: "mmcblk0".into(),
            size_human: "58.2G".into(),
            model: "eMMC".into(),
            tran: Some("mmc".into()),
            removable: false,
        }];
        assert_eq!(
            select_default_target(None, &info, &hayato_cands, &["mmcblk1".into()]),
            "/dev/mmcblk0"
        );

        info.boot_type = BootType::Uefi;
        info.install_target = None;
        let laptop_cands = vec![
            TargetCandidate {
                path: "/dev/sda".into(),
                short_name: "sda".into(),
                size_human: "32G".into(),
                model: "USB Stick".into(),
                tran: Some("usb".into()),
                removable: true,
            },
            TargetCandidate {
                path: "/dev/nvme0n1".into(),
                short_name: "nvme0n1".into(),
                size_human: "512G".into(),
                model: "WD Black".into(),
                tran: Some("nvme".into()),
                removable: false,
            },
        ];
        assert_eq!(
            select_default_target(None, &info, &laptop_cands, &["sdb".into()]),
            "/dev/nvme0n1"
        );
    }

    #[test]
    fn check_summary_reports_safety_and_boot_type() {
        let mut preflight = Preflight {
            device_info: DeviceInfo::default(),
            soc_model: "MT8192".into(),
            total_ram: "4.0 GiB".into(),
            power_source: "AC".into(),
            root_source: "/dev/mmcblk0p3".into(),
            target_disk: "/dev/mmcblk0".into(),
            target_size: "58 GiB".into(),
            candidates: Vec::new(),
            is_safe: false,
            refusal_reason: Some("already running from /dev/mmcblk0".into()),
            installed_notice: None,
            hibernate_swap_detected: false,
            tools: Vec::new(),
        };

        let (ok, summary) = preflight.check_summary();
        assert!(!ok);
        assert!(summary.contains("unsafe:"));
        assert!(summary.contains("boot=depthcharge"));

        preflight.device_info.boot_type = BootType::Uefi;
        preflight.target_disk = "/dev/nvme0n1".into();
        preflight.root_source = "/dev/sda2".into();
        preflight.is_safe = true;
        preflight.refusal_reason = None;

        let (ok, summary) = preflight.check_summary();
        assert!(ok);
        assert!(summary.contains("ok: boot=uefi"));
        assert!(summary.contains("/dev/nvme0n1"));
    }

    #[test]
    fn formats_dt_compatibles_for_hayato_and_kukui() {
        assert_eq!(
            format_dt_compatible(b"google,hayato-r1\0mediatek,mt8192\0").as_deref(),
            Some("Google Hayato (MediaTek MT8192)")
        );
        assert_eq!(
            format_dt_compatible(b"google,krane-sku176\0google,krane\0mediatek,mt8183\0")
                .as_deref(),
            Some("Google Kukui (MediaTek MT8183)")
        );
        assert_eq!(
            format_dt_compatible(b"google,juniper-sku16\0mediatek,mt8183\0").as_deref(),
            Some("Google Kukui (MediaTek MT8183)")
        );
    }

    #[test]
    fn detects_chromeos_usbpd_charger_and_sbs_battery_ignoring_hid_stylus() {
        let dir = std::env::temp_dir().join(format!("hayato-power-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("CROS_USBPD_CHARGER0")).unwrap();
        fs::create_dir_all(dir.join("sbs-8-000b")).unwrap();
        fs::create_dir_all(dir.join("hid-stylus-battery")).unwrap();

        fs::write(dir.join("CROS_USBPD_CHARGER0/type"), "USB\n").unwrap();
        fs::write(dir.join("CROS_USBPD_CHARGER0/online"), "1\n").unwrap();
        fs::write(dir.join("sbs-8-000b/type"), "Battery\n").unwrap();
        fs::write(dir.join("sbs-8-000b/capacity"), "94\n").unwrap();
        fs::write(dir.join("hid-stylus-battery/type"), "Battery\n").unwrap();
        fs::write(dir.join("hid-stylus-battery/scope"), "Device\n").unwrap();
        fs::write(dir.join("hid-stylus-battery/capacity"), "0\n").unwrap();

        assert_eq!(detect_power_from(&dir), "AC connected · Battery 94%");

        fs::write(dir.join("CROS_USBPD_CHARGER0/online"), "0\n").unwrap();
        assert_eq!(detect_power_from(&dir), "Battery 94% (unplugged)");

        let _ = fs::remove_dir_all(&dir);
    }
}
