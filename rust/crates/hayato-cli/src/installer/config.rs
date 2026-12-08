//! Configuration data structures, validation rules, and safe serialization for the Hayato installer.

use std::fmt;

use serde::{Deserialize, Serialize};

/// Installation mode: interactive customization (`Fresh`) or headless live clone (`Clone`).
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum InstallMode {
    #[default]
    Fresh,
    Clone,
}

/// Target configuration for a complete Hayato installation onto storage.
#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct InstallConfig {
    /// Whether to apply new identity/locale/password (`Fresh`) or clone live user (`Clone`).
    #[serde(default)]
    pub mode: InstallMode,
    /// Full display name of the primary user (e.g., "Bruno").
    pub fullname: String,
    /// POSIX username for system login and home directory (e.g., "brunux").
    pub username: String,
    /// Plaintext password kept out of serialization/logs; transferred transiently over stdin pipe.
    #[serde(default, skip_serializing)]
    pub password: String,
    /// Confirmation password kept out of serialization/logs.
    #[serde(default, skip_serializing)]
    pub password_confirm: String,
    /// System hostname (default "hayato").
    pub hostname: String,
    /// Selected IANA timezone (default "UTC" or system-detected).
    pub timezone: String,
    /// Selected system locale (default "en_US.UTF-8").
    pub locale: String,
    /// Selected console and X11/Wayland keyboard layout (default "us").
    pub keymap: String,
    /// Whether to erase inherited machine identity and generate fresh SSH host keys.
    pub regenerate_ssh_keys: bool,
    /// Whether to wire `resume=LABEL=hayato_swap` (or preserve existing `resume=`) into
    /// the installed bootloader command line for hibernation (user supplies swap storage).
    #[serde(default)]
    pub enable_hibernate: bool,
    /// Target block device path (e.g., "/dev/mmcblk0" or "/dev/nvme0n1").
    pub target_disk: String,
    /// Whether to run in non-destructive dry-run simulation mode.
    pub dry_run: bool,
    /// Explicit shared IPC/log directory (used by elevated worker `/run/hayato-install`).
    #[serde(default)]
    pub state_dir: Option<String>,
}

/// Private transient stdin payload sent from the unprivileged TUI to root `hayato installer apply --stdin`.
#[derive(Serialize, Deserialize)]
pub struct ApplyRequest {
    pub config: InstallConfig,
    #[serde(default)]
    pub secret_password: Option<String>,
}

impl fmt::Debug for InstallConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("InstallConfig")
            .field("mode", &self.mode)
            .field("fullname", &self.fullname)
            .field("username", &self.username)
            .field("password", &"<redacted>")
            .field("hostname", &self.hostname)
            .field("timezone", &self.timezone)
            .field("locale", &self.locale)
            .field("keymap", &self.keymap)
            .field("regenerate_ssh_keys", &self.regenerate_ssh_keys)
            .field("enable_hibernate", &self.enable_hibernate)
            .field("target_disk", &self.target_disk)
            .field("dry_run", &self.dry_run)
            .field("state_dir", &self.state_dir)
            .finish()
    }
}

impl Default for InstallConfig {
    fn default() -> Self {
        Self {
            mode: InstallMode::Fresh,
            fullname: "Hayato User".to_string(),
            username: "brunux".to_string(),
            password: String::new(),
            password_confirm: String::new(),
            hostname: "hayato".to_string(),
            timezone: "UTC".to_string(),
            locale: "en_US.UTF-8".to_string(),
            keymap: "us".to_string(),
            regenerate_ssh_keys: true,
            enable_hibernate: false,
            target_disk: "/dev/mmcblk0".to_string(),
            dry_run: false,
            state_dir: None,
        }
    }
}

impl InstallConfig {
    /// Validate all user credential and hostname fields.
    pub fn validate_user_fields(&self) -> Result<(), &'static str> {
        validate_username(&self.username)?;
        validate_password(&self.password, &self.password_confirm)?;
        validate_hostname(&self.hostname)?;
        self.validate_text_fields()
    }

    /// Full name and timezone: no colons, control characters or path escapes.
    fn validate_text_fields(&self) -> Result<(), &'static str> {
        if self
            .fullname
            .chars()
            .any(|c| matches!(c, ':' | '\n' | '\r' | '\0') || c.is_control())
        {
            return Err("Full name cannot contain colons or control characters");
        }
        if self.timezone.contains("..")
            || self.timezone.starts_with('/')
            || self
                .timezone
                .chars()
                .any(|c| matches!(c, '\n' | '\r' | '\0') || c.is_control())
        {
            return Err("Invalid timezone path");
        }
        Ok(())
    }

    /// Everything the root worker checks before it touches a disk (C-002): the
    /// worker never trusts the UI's validation, because `apply` also takes a
    /// config file or a stdin payload written by hand. The password is checked
    /// separately ([`validate_worker_password`]) because it arrives as a secret.
    pub fn validate_for_worker(&self) -> Result<(), &'static str> {
        validate_username(&self.username)?;
        validate_hostname(&self.hostname)?;
        self.validate_text_fields()?;
        validate_locale(&self.locale)?;
        validate_keymap(&self.keymap)?;
        validate_target_path(&self.target_disk)
    }
}

/// A locale name such as `en_US.UTF-8` or `sr_RS@latin`: it is written into
/// `/etc/default/locale` and `locale.gen`, so only `[A-Za-z0-9_.@-]`.
pub fn validate_locale(locale: &str) -> Result<(), &'static str> {
    if locale.is_empty() || locale.len() > 64 {
        return Err("Locale must be 1-64 characters");
    }
    if !locale
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '@' | '-'))
    {
        return Err("Locale can only contain letters, digits, '_', '.', '@' and '-'");
    }
    Ok(())
}

/// An XKB layout such as `us` or `latam`: it is written into quoted config
/// lines, so only `[A-Za-z0-9_-]`.
pub fn validate_keymap(keymap: &str) -> Result<(), &'static str> {
    if keymap.is_empty() || keymap.len() > 32 {
        return Err("Keyboard layout must be 1-32 characters");
    }
    if !keymap
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-'))
    {
        return Err("Keyboard layout can only contain letters, digits, '_' and '-'");
    }
    Ok(())
}

/// The target is a `/dev/...` path. That it is a whole disk the system is not
/// running from is checked against sysfs by `preflight::check_machine_safety`.
pub fn validate_target_path(target: &str) -> Result<(), &'static str> {
    if !target.starts_with("/dev/")
        || target.contains("..")
        || target.chars().any(|c| c.is_whitespace() || c.is_control())
    {
        return Err("Target disk must be a /dev/ block device path");
    }
    Ok(())
}

/// The password the live image ships (core `rootfs-setup.sh` `USERPASS`). An
/// installed system never keeps it.
pub const LIVE_DEFAULT_PASSWORD: &str = "debian";

/// The worker's password rule (G-018): a Fresh install sets the user's own
/// password, so it needs one, and not the live default. A Clone keeps the live
/// account as it is.
pub fn validate_worker_password(
    mode: InstallMode,
    secret: Option<&str>,
) -> Result<(), &'static str> {
    if let Some(pw) = secret
        && pw.chars().any(|c| matches!(c, '\n' | '\r' | '\0'))
    {
        return Err("Password cannot contain newline or NUL characters");
    }
    if mode == InstallMode::Clone {
        return Ok(());
    }
    match secret {
        None | Some("") => Err("A Fresh install needs a password for the new account"),
        Some(LIVE_DEFAULT_PASSWORD) => Err("Choose a password other than the live image default"),
        Some(_) => Ok(()),
    }
}

/// Reject a username another account or group already owns on the live system
/// (C-003): `daemon`, `www-data` or `sudo` pass the syntax check but make
/// `useradd` fail after the copy, past the point of no return. The uid-1000
/// account (renamed in place) and its own group are allowed.
pub fn validate_username_available(
    name: &str,
    passwd: &str,
    group: &str,
) -> Result<(), &'static str> {
    let mut live_user: Option<&str> = None;
    for line in passwd.lines() {
        let cols: Vec<&str> = line.split(':').collect();
        if cols.len() >= 3 {
            if cols[2] == "1000" {
                live_user = Some(cols[0]);
            } else if cols[0] == name {
                return Err("Username is already used by a system account");
            }
        }
    }
    if live_user == Some(name) {
        return Ok(());
    }
    for line in group.lines() {
        let gname = line.split(':').next().unwrap_or("");
        if gname == name && live_user != Some(gname) {
            return Err("Username is already used by a system group");
        }
    }
    Ok(())
}

/// [`validate_username_available`] against this machine's `/etc/passwd` and
/// `/etc/group` (both world-readable; the target is a copy of them).
pub fn check_username_available_on_host(name: &str) -> Result<(), &'static str> {
    let passwd = std::fs::read_to_string("/etc/passwd").unwrap_or_default();
    let group = std::fs::read_to_string("/etc/group").unwrap_or_default();
    validate_username_available(name, &passwd, &group)
}

/// Derive short confirmation token from block device path (e.g., `/dev/nvme0n1` -> `nvme0n1`).
pub fn target_short_name(target_disk: &str) -> &str {
    target_disk
        .trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or(target_disk)
}

/// Validate username against strict POSIX rules: `^[a-z_][a-z0-9_-]{0,31}$`.
/// Rejects empty usernames, root, and illegal characters.
pub fn validate_username(name: &str) -> Result<(), &'static str> {
    if name.is_empty() {
        return Err("Username cannot be empty");
    }
    if name.len() > 32 {
        return Err("Username must be at most 32 characters");
    }
    if name == "root" {
        return Err("Username 'root' is reserved");
    }
    let mut chars = name.chars();
    let first = chars.next().unwrap();
    if !first.is_ascii_lowercase() && first != '_' {
        return Err("Username must start with a lowercase letter or underscore");
    }
    for c in chars {
        if !c.is_ascii_lowercase() && !c.is_ascii_digit() && c != '_' && c != '-' {
            return Err(
                "Username can only contain lowercase letters, numbers, hyphens, and underscores",
            );
        }
    }
    Ok(())
}

/// Validate that password is non-empty, contains no newline/control characters, and matches the confirmation.
pub fn validate_password(p1: &str, p2: &str) -> Result<(), &'static str> {
    if p1.is_empty() {
        return Err("Password cannot be empty");
    }
    if p1 == LIVE_DEFAULT_PASSWORD {
        return Err("Choose a password other than the live image default");
    }
    if p1.chars().any(|c| matches!(c, '\n' | '\r' | '\0')) {
        return Err("Password cannot contain newline or NUL characters");
    }
    if p1 != p2 {
        return Err("Passwords do not match");
    }
    Ok(())
}

/// Validate system hostname syntax: alphanumeric and hyphens, 1-63 chars, no leading/trailing hyphen.
pub fn validate_hostname(host: &str) -> Result<(), &'static str> {
    if host.is_empty() {
        return Err("Hostname cannot be empty");
    }
    if host.len() > 63 {
        return Err("Hostname must be at most 63 characters");
    }
    if host.starts_with('-') || host.ends_with('-') {
        return Err("Hostname cannot start or end with a hyphen");
    }
    for c in host.chars() {
        if !c.is_ascii_alphanumeric() && c != '-' {
            return Err("Hostname can only contain letters, numbers, and hyphens");
        }
    }
    Ok(())
}

/// Validate typed confirmation string against target disk name or explicit DESTROY keyword.
pub fn validate_confirmation(input: &str, target_name: &str) -> bool {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return false;
    }
    trimmed == target_name || trimmed.eq_ignore_ascii_case("DESTROY")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn username_validation_accepts_posix_identifiers() {
        assert!(validate_username("brunux").is_ok());
        assert!(validate_username("_service").is_ok());
        assert!(validate_username("user-123").is_ok());
        assert!(validate_username("u_456").is_ok());
    }

    #[test]
    fn username_validation_rejects_invalid_names() {
        assert_eq!(validate_username(""), Err("Username cannot be empty"));
        assert_eq!(
            validate_username("root"),
            Err("Username 'root' is reserved")
        );
        assert_eq!(
            validate_username("123user"),
            Err("Username must start with a lowercase letter or underscore")
        );
        assert_eq!(
            validate_username("Brunux"),
            Err("Username must start with a lowercase letter or underscore")
        );
        assert_eq!(
            validate_username("user name"),
            Err("Username can only contain lowercase letters, numbers, hyphens, and underscores")
        );
        assert_eq!(
            validate_username("user@home"),
            Err("Username can only contain lowercase letters, numbers, hyphens, and underscores")
        );
        let long = "a".repeat(33);
        assert_eq!(
            validate_username(&long),
            Err("Username must be at most 32 characters")
        );
    }

    #[test]
    fn password_matching_logic() {
        assert!(validate_password("secret123", "secret123").is_ok());
        assert_eq!(validate_password("", ""), Err("Password cannot be empty"));
        assert_eq!(
            validate_password("abc", "xyz"),
            Err("Passwords do not match")
        );
    }

    #[test]
    fn hostname_validation_rules() {
        assert!(validate_hostname("hayato").is_ok());
        assert!(validate_hostname("chromebook-mt8192").is_ok());
        assert!(validate_hostname("host1").is_ok());
        assert_eq!(validate_hostname(""), Err("Hostname cannot be empty"));
        assert_eq!(
            validate_hostname("-invalid"),
            Err("Hostname cannot start or end with a hyphen")
        );
        assert_eq!(
            validate_hostname("invalid-"),
            Err("Hostname cannot start or end with a hyphen")
        );
        assert_eq!(
            validate_hostname("host.local"),
            Err("Hostname can only contain letters, numbers, and hyphens")
        );
        let long = "h".repeat(64);
        assert_eq!(
            validate_hostname(&long),
            Err("Hostname must be at most 63 characters")
        );
    }

    #[test]
    fn password_rejects_the_live_default() {
        assert_eq!(
            validate_password("debian", "debian"),
            Err("Choose a password other than the live image default")
        );
    }

    #[test]
    fn worker_revalidates_locale_keymap_timezone_and_target() {
        let good = InstallConfig::default();
        assert!(good.validate_for_worker().is_ok());

        let mut c = good.clone();
        c.locale = "en_US.UTF-8\nLC_ALL=x".into();
        assert!(c.validate_for_worker().is_err());
        assert!(validate_locale("sr_RS@latin").is_ok());

        let mut c = good.clone();
        c.keymap = "us\" xkb_variant \"x".into();
        assert!(c.validate_for_worker().is_err());
        assert!(validate_keymap("latam").is_ok());

        let mut c = good.clone();
        c.timezone = "../../etc/shadow".into();
        assert!(c.validate_for_worker().is_err());
        c.timezone = "/etc/shadow".into();
        assert!(c.validate_for_worker().is_err());

        let mut c = good.clone();
        c.fullname = "a:b".into();
        assert!(c.validate_for_worker().is_err());

        let mut c = good.clone();
        c.target_disk = "mmcblk0".into();
        assert!(c.validate_for_worker().is_err());
        c.target_disk = "/dev/../etc".into();
        assert!(c.validate_for_worker().is_err());
    }

    #[test]
    fn worker_password_rule_follows_the_install_mode() {
        let fresh = InstallMode::Fresh;
        assert!(validate_worker_password(fresh, None).is_err());
        assert!(validate_worker_password(fresh, Some("")).is_err());
        assert!(validate_worker_password(fresh, Some("debian")).is_err());
        assert!(validate_worker_password(fresh, Some("a\nb")).is_err());
        assert!(validate_worker_password(fresh, Some("s3cret")).is_ok());
        assert!(validate_worker_password(InstallMode::Clone, None).is_ok());
        assert!(validate_worker_password(InstallMode::Clone, Some("a\0")).is_err());
    }

    #[test]
    fn usernames_owned_by_system_accounts_or_groups_are_refused() {
        let passwd = "root:x:0:0::/root:/bin/bash\n\
                      daemon:x:1:1::/usr/sbin:/usr/sbin/nologin\n\
                      _apt:x:42:65534::/nonexistent:/usr/sbin/nologin\n\
                      debian:x:1000:1000:Debian:/home/debian:/bin/bash\n";
        let group = "root:x:0:\nsudo:x:27:debian\naudio:x:29:debian\ndebian:x:1000:\n";
        for taken in ["daemon", "_apt"] {
            assert_eq!(
                validate_username_available(taken, passwd, group),
                Err("Username is already used by a system account")
            );
        }
        for taken in ["sudo", "audio"] {
            assert_eq!(
                validate_username_available(taken, passwd, group),
                Err("Username is already used by a system group")
            );
        }
        assert!(validate_username_available("debian", passwd, group).is_ok());
        assert!(validate_username_available("bruno", passwd, group).is_ok());
    }

    #[test]
    fn confirmation_gate_matching() {
        assert!(validate_confirmation("mmcblk0", "mmcblk0"));
        assert!(validate_confirmation("  nvme0n1  ", "nvme0n1"));
        assert!(validate_confirmation("DESTROY", "mmcblk0"));
        assert!(validate_confirmation("destroy", "nvme0n1"));
        assert!(!validate_confirmation("", "mmcblk0"));
        assert!(!validate_confirmation("sda", "mmcblk0"));
        assert!(!validate_confirmation("yes", "mmcblk0"));
    }

    #[test]
    fn secrets_never_leak_into_debug_or_serialized_config() {
        let cfg = InstallConfig {
            password: "ultra-secret-password".to_string(),
            password_confirm: "ultra-secret-password".to_string(),
            ..Default::default()
        };
        let debug = format!("{cfg:?}");
        let json = serde_json::to_string(&cfg).unwrap();
        assert!(!debug.contains("ultra-secret-password"));
        assert!(!json.contains("ultra-secret-password"));
    }

    #[test]
    fn target_short_name_handles_all_block_paths() {
        assert_eq!(target_short_name("/dev/mmcblk0"), "mmcblk0");
        assert_eq!(target_short_name("/dev/nvme0n1"), "nvme0n1");
        assert_eq!(target_short_name("/dev/vda/"), "vda");
    }
}
