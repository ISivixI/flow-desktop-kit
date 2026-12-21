//! Which systems are on this PC, worked out from the firmware's boot entries.

use crate::efi::{Entry, Vars};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct System {
    pub id: u16,
    /// Picks the logo: "windows", "fedora"... or "linux".
    pub kind: String,
    pub name: String,
    /// Such as "Kingston 1 TB".
    pub disk: String,
    pub part: String,
    pub loader: String,
}

/// The systems known by name. The first word found in the entry's name wins, then its folder
/// on the EFI partition: Bazzite, for one, keeps its files in Fedora's folder.
const KNOWN: &[(&str, &str, &str)] = &[
    ("windows", "windows", "Windows"), ("microsoft", "windows", "Windows"),
    ("bazzite", "bazzite", "Bazzite"), ("flowos", "flow", "Flow OS"), ("flow", "flow", "Flow OS"),
    ("nobara", "nobara", "Nobara"), ("fedora", "fedora", "Fedora Linux"), ("kubuntu", "ubuntu", "Kubuntu"),
    ("ubuntu", "ubuntu", "Ubuntu"), ("mint", "mint", "Linux Mint"), ("pop", "pop", "Pop!_OS"),
    ("zorin", "zorin", "Zorin OS"), ("debian", "debian", "Debian"), ("manjaro", "manjaro", "Manjaro"),
    ("endeavour", "endeavouros", "EndeavourOS"), ("cachyos", "cachyos", "CachyOS"),
    ("garuda", "garuda", "Garuda Linux"), ("steamos", "steamos", "SteamOS"), ("arch", "arch", "Arch Linux"),
    ("opensuse", "opensuse", "openSUSE"), ("nixos", "nixos", "NixOS"), ("gentoo", "gentoo", "Gentoo"),
];

fn plain(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

fn known(text: &str) -> Option<(&'static str, &'static str)> {
    let words: Vec<String> = text.split(|c: char| !c.is_alphanumeric()).map(plain).collect();
    let all = plain(text);
    // Short names only as whole words: "arch" must not match "search".
    KNOWN.iter().find(|(key, ..)| if key.len() > 4 { all.contains(key) } else { words.iter().any(|w| w == key) })
        .map(|(_, kind, name)| (*kind, *name))
}

/// `\EFI\fedora\shimx64.efi` gives `fedora`.
fn folder(loader: &str) -> &str {
    let mut p = loader.split('\\').filter(|s| !s.is_empty());
    match (p.next(), p.next(), p.next()) {
        (Some(efi), Some(f), Some(_)) if efi.eq_ignore_ascii_case("efi") => f,
        _ => "",
    }
}

fn identify(e: &Entry) -> Option<(String, String)> {
    let dir = folder(&e.loader);
    if e.name.to_lowercase().contains("installer") {
        return None;
    }
    if let Some((kind, name)) = known(&e.name).or_else(|| known(dir)) {
        return Some((kind.into(), name.into()));
    }
    // The fallback loader (USB sticks, "UEFI OS") doesn't say what it starts.
    if dir.is_empty() || dir.eq_ignore_ascii_case("boot") || e.name.trim().is_empty() {
        return None;
    }
    Some(("linux".into(), e.name.trim().into()))
}

fn same(a: &Entry, b: &Entry) -> bool {
    a.part == b.part && a.loader.eq_ignore_ascii_case(&b.loader)
}

/// The systems other than the running one. `disk_of` names the disk an EFI partition is on, or
/// `None` when it isn't plugged in.
pub fn others(entries: &[Entry], current: Option<u16>, here: &str, disk_of: impl Fn(&str) -> Option<String>) -> Vec<System> {
    let running = current.and_then(|id| entries.iter().find(|e| e.id == id));
    let mut found: Vec<System> = Vec::new();
    for (i, e) in entries.iter().enumerate() {
        if !e.active || running.is_some_and(|r| same(r, e)) || entries[..i].iter().any(|x| x.active && same(x, e) && identify(x).is_some()) {
            continue;
        }
        let Some((kind, name)) = identify(e) else { continue };
        if kind == here || plain(&name) == plain(here) {
            continue;
        }
        let Some(disk) = disk_of(&e.part) else { continue };
        found.push(System { id: e.id, kind, name, disk, part: e.part.clone(), loader: e.loader.clone() });
    }
    found
}

/// The running system: its logo and name.
pub fn here() -> (String, String) {
    let text = std::fs::read_to_string("/etc/os-release").unwrap_or_default();
    let get = |key: &str| text.lines().find_map(|l| l.strip_prefix(key)?.strip_prefix('='))
        .map(|v| v.trim_matches(['"', '\'']).to_string()).filter(|v| !v.is_empty());
    let name = get("NAME").unwrap_or_else(|| "Linux".into());
    match known(&name) {
        Some((kind, pretty)) => (kind.into(), pretty.into()),
        None => (get("ID").unwrap_or_else(|| "linux".into()), name),
    }
}

/// The systems on this PC other than this one.
pub fn detect(vars: &Vars) -> Vec<System> {
    others(&vars.entries(), vars.current(), &here().0, |part| disk_name(&device(part)?))
}

/// `/dev/nvme0n1p1` for a GPT partition id, if that disk is here.
pub fn device(part: &str) -> Option<PathBuf> {
    std::fs::canonicalize(Path::new("/dev/disk/by-partuuid").join(part)).ok()
}

/// "Kingston 1 TB" for a partition (or a whole disk).
pub fn disk_name(dev: &Path) -> Option<String> {
    let sys = std::fs::canonicalize(Path::new("/sys/class/block").join(dev.file_name()?)).ok()?;
    let disk = if sys.join("partition").exists() { sys.parent()?.to_path_buf() } else { sys };
    let read = |f: &str| std::fs::read_to_string(disk.join(f)).unwrap_or_default().trim().to_string();
    Some(label(&read("device/model"), read("size").parse::<u64>().unwrap_or(0) * 512))
}

fn label(model: &str, bytes: u64) -> String {
    let gb = bytes as f64 / 1e9;
    // Disks are sold in round sizes: 960 GB stays, 1000.2 GB is 1 TB.
    let size = if gb >= 995.0 { format!("{} TB", (gb / 100.0).round() / 10.0) } else { format!("{gb:.0} GB") };
    let first = model.split_whitespace().next().unwrap_or("");
    let maker = if first.is_empty() || first.eq_ignore_ascii_case("ata") || first.contains(|c: char| c.is_ascii_digit()) {
        if first.starts_with("ST") { "Seagate".into() } else if first.starts_with("CT") { "Crucial".into() } else { "Disk".to_string() }
    } else if first.len() > 3 && first.chars().all(|c| c.is_ascii_uppercase()) {
        format!("{}{}", &first[..1], first[1..].to_lowercase())
    } else {
        first.to_string()
    };
    format!("{maker} {size}")
}

/// The disk the running system is on.
pub fn root_disk() -> String {
    let info = std::fs::read_to_string("/proc/self/mountinfo").unwrap_or_default();
    info.lines().find_map(|l| {
        let (left, right) = l.split_once(" - ")?;
        (left.split(' ').nth(4)? == "/").then(|| right.split(' ').nth(1).map(PathBuf::from))?
    }).and_then(|d| std::fs::canonicalize(d).ok()).and_then(|d| disk_name(&d)).unwrap_or_else(|| "This disk".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn e(id: u16, name: &str, part: &str, loader: &str) -> Entry {
        Entry { id, active: true, name: name.into(), part: part.into(), loader: loader.into() }
    }

    fn found(entries: &[Entry], current: u16) -> Vec<(u16, String)> {
        others(entries, Some(current), "flow", |p| (p != "gone").then(|| "Disk".into()))
            .into_iter().map(|s| (s.id, s.name)).collect()
    }

    #[test]
    fn a_pc_with_four_systems() {
        let all = [
            e(0, "Windows Boot Manager", "a", "\\EFI\\Microsoft\\Boot\\bootmgfw.efi"),
            e(1, "Fedora", "a", "\\EFI\\fedora\\shimx64.efi"),
            e(2, "FlowOS", "b", "\\EFI\\FlowOS\\grubx64.efi"),
            e(3, "Bazzite", "b", "\\EFI\\fedora\\shimx64.efi"),
            e(4, "Sivix installer", "b", "\\EFI\\BOOT\\BOOTX64.EFI"),
            e(5, "UEFI OS", "b", "\\EFI\\BOOT\\BOOTX64.EFI"),
            e(6, "Debian", "gone", "\\EFI\\debian\\shimx64.efi"),
            e(7, "Fedora", "a", "\\efi\\fedora\\SHIMX64.EFI"),
        ];
        assert_eq!(found(&all, 2), [(0, "Windows".into()), (1, "Fedora Linux".into()), (3, "Bazzite".into())]);
    }

    #[test]
    fn the_running_system_never_shows_twice() {
        // Started through the fallback loader: its own entry is still recognised as this system.
        let all = [e(0, "UEFI OS", "b", "\\EFI\\BOOT\\BOOTX64.EFI"), e(1, "Flow OS", "b", "\\EFI\\flow\\grubx64.efi")];
        assert_eq!(found(&all, 0), []);
    }

    #[test]
    fn unknown_systems_keep_their_own_name() {
        let all = [e(1, "Solus", "a", "\\EFI\\solus\\grub.efi"), e(2, "Research Linux", "a", "\\EFI\\lab\\grub.efi")];
        assert_eq!(found(&all, 9), [(1, "Solus".into()), (2, "Research Linux".into())]);
    }

    #[test]
    fn disks_have_short_names() {
        assert_eq!(label("KINGSTON SNV2S1000G", 1_000_204_886_016), "Kingston 1 TB");
        assert_eq!(label("WDC PC SN530 SDBPNPZ-512G", 512_110_190_592), "WDC 512 GB");
        assert_eq!(label("ST2000DM008-2FR102", 2_000_398_934_016), "Seagate 2 TB");
        assert_eq!(label("", 64_000_000_000), "Disk 64 GB");
    }
}
