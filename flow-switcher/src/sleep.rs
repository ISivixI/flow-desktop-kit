//! Whether this system can save its open apps to disk and restart, and what is missing if not.

use std::path::Path;

pub const GIB: u64 = 1 << 30;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ready {
    Yes,
    /// "Set up" can fix it, using this much disk space (0 when only the startup files change).
    SetUp { gib: u64 },
    /// Nothing the app can do about it.
    No(String),
}

fn read(p: &str) -> String {
    std::fs::read_to_string(p).unwrap_or_default()
}

pub fn ram() -> u64 {
    read("/proc/meminfo").lines().find_map(|l| l.strip_prefix("MemTotal:")?.split_whitespace().next()?.parse::<u64>().ok())
        .unwrap_or(0) * 1024
}

/// Swap on a real disk. Compressed swap in memory (zram) is lost when the PC restarts.
pub fn disk_swap(swaps: &str) -> u64 {
    swaps.lines().skip(1).filter_map(|l| {
        let f: Vec<&str> = l.split_whitespace().collect();
        (!f.first()?.contains("/zram")).then(|| f.get(2)?.parse::<u64>().ok())?
    }).sum::<u64>() * 1024
}

/// As much as there is memory, in whole GiB.
pub fn swap_gib() -> u64 {
    ram().div_ceil(GIB)
}

/// Whether what starts this system knows how to bring saved apps back. Saving without that
/// would lose them, so an unknown setup counts as no.
pub fn resumes() -> bool {
    if read("/proc/cmdline").split_whitespace().any(|a| a == "noresume") {
        return false;
    }
    if Path::new("/etc/mkinitcpio.conf").exists() {
        let mut text = read("/etc/mkinitcpio.conf");
        for f in std::fs::read_dir("/etc/mkinitcpio.conf.d").into_iter().flatten().flatten() {
            text.push_str(&read(f.path().to_str().unwrap_or("")));
            text.push('\n');
        }
        return Path::new(HOOK_FILE).exists() || hooks(&text);
    }
    // dracut leaves the resume step out unless it saw a reason for it when it last ran.
    Path::new(DRACUT_FILE).exists() || read("/proc/cmdline").split_whitespace().any(|a| a.starts_with("resume="))
}

/// Added by "Set up": puts the resume step into mkinitcpio's list.
pub const HOOK_FILE: &str = "/etc/mkinitcpio.conf.d/90-flow-switcher.conf";

pub const DRACUT_FILE: &str = "/etc/dracut.conf.d/90-flow-switcher.conf";

fn hooks(conf: &str) -> bool {
    conf.lines().map(str::trim).filter(|l| l.starts_with("HOOKS=") || l.starts_with("HOOKS+="))
        .any(|l| l.split(|c: char| !c.is_alphanumeric() && c != '-').any(|w| w == "systemd" || w == "resume"))
}

pub fn check() -> Ready {
    let lock = read("/sys/kernel/security/lockdown");
    if !lock.is_empty() && !lock.contains("[none]") {
        return Ready::No("Secure Boot is on, and Linux can't save your open apps while it is.".into());
    }
    let modes = read("/sys/power/disk");
    if !read("/sys/power/state").contains("disk") || !modes.contains("reboot") {
        return Ready::No("This system can't save your open apps to disk.".into());
    }
    // The kernel keeps what it saves to about two fifths of memory where it can.
    if disk_swap(&read("/proc/swaps")) < ram() / 2 {
        return Ready::SetUp { gib: swap_gib() };
    }
    if !resumes() {
        return Ready::SetUp { gib: 0 };
    }
    Ready::Yes
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn swap_in_memory_does_not_count() {
        let t = "Filename Type Size Used Priority\n/dev/zram0 partition 8388604 0 100\n/swap/file file 1024 0 -2\n";
        assert_eq!(disk_swap(t), 1024 * 1024);
    }

    #[test]
    fn finds_the_resume_step() {
        assert!(hooks("HOOKS=(base systemd autodetect)"));
        assert!(hooks("HOOKS=(base udev resume filesystems)"));
        assert!(!hooks("#HOOKS=(base systemd)\nHOOKS=(base udev filesystems)"));
        assert!(!hooks("HOOKS=(base udev)\n# resume later"));
    }
}
