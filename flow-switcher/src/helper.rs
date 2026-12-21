//! The part of OS Switcher that runs as root. It is started through pkexec, takes only the
//! commands below, and works out for itself what they mean on this PC.
//!
//!   flow-switcher-helper allow            install itself, and let this user run it
//!   flow-switcher-helper restart ID NAME  start that boot entry next, once, and restart
//!   flow-switcher-helper switch ID NAME   the same, but save the open apps to disk first
//!   flow-switcher-helper gone             list boot entries whose system was deleted
//!   flow-switcher-helper setup            make room to save open apps
//!   flow-switcher-helper remove           undo "setup" and "allow"

use flow_switcher::efi::Vars;
use flow_switcher::sleep::{self, Ready, DRACUT_FILE, GIB, HOOK_FILE};
use flow_switcher::{systems, HELPER};
use std::ffi::CStr;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::{Command, ExitCode, Stdio};
use std::time::Duration;

type Res<T = ()> = Result<T, String>;

const RULE: &str = "/etc/polkit-1/rules.d/49-flow-switcher.rules";
const SLEEP_CONF: &str = "/run/systemd/sleep.conf.d/90-flow-switcher.conf";
const DIR: &str = "/var/lib/flow-switcher";
const SWAP: &str = "/var/lib/flow-switcher/swap";
const FSTAB: &str = "/etc/fstab";
const MARK: &str = "# OS Switcher: where open apps are saved";

/// Runs a system tool, and gives what it printed or why it failed.
fn run(program: &str, args: &[&str]) -> Res<String> {
    let out = Command::new(program).args(args).stdin(Stdio::null()).output()
        .map_err(|e| format!("{program} didn't start: {e}"))?;
    if out.status.success() {
        return Ok(String::from_utf8_lossy(&out.stdout).into_owned());
    }
    let err = String::from_utf8_lossy(&out.stderr);
    Err(format!("{program}: {}", err.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("failed").trim()))
}

fn write(path: &str, text: &str) -> Res {
    let fail = |e| format!("couldn't write {path}: {e}");
    fs::create_dir_all(Path::new(path).parent().unwrap()).map_err(fail)?;
    // Written beside it and moved into place, so a power cut never leaves half a file.
    let tmp = format!("{path}.flow-switcher-new");
    fs::write(&tmp, text).map_err(fail)?;
    fs::set_permissions(&tmp, fs::Permissions::from_mode(0o644)).map_err(fail)?;
    fs::File::open(&tmp).and_then(|f| f.sync_all()).map_err(fail)?;
    fs::rename(&tmp, path).map_err(fail)?;
    label(path)
}

/// On systems with SELinux (Fedora), gives new files the label that lets the system read them.
fn label(path: &str) -> Res {
    if !Path::new("/sys/fs/selinux/enforce").exists() {
        return Ok(());
    }
    run("restorecon", &["-RF", "--", path]).map(drop)
}

// ---------------------------------------------------------------- allow

fn allow() -> Res {
    let uid: u32 = std::env::var("PKEXEC_UID").ok().and_then(|v| v.parse().ok())
        .ok_or("start this from OS Switcher")?;
    let user = unsafe {
        let p = libc::getpwuid(uid);
        if p.is_null() { return Err("this account has no name".into()) }
        CStr::from_ptr((*p).pw_name).to_string_lossy().into_owned()
    };
    // The name goes into a rule file, so nothing that could end the text early.
    if user.is_empty() || !user.chars().all(|c| c.is_alphanumeric() || "_-.@".contains(c)) {
        return Err(format!("can't write a rule for the account name {user}"));
    }
    let program = fs::read("/proc/self/exe").map_err(|e| e.to_string())?;
    write(RULE, &format!(
        "// Written by OS Switcher. Lets {user} choose which system starts next without a password.\n\
         polkit.addRule(function(action, subject) {{\n    \
         if (action.id == \"org.freedesktop.policykit.exec\" && action.lookup(\"program\") == \"{HELPER}\" &&\n        \
         subject.user == \"{user}\" && subject.active && subject.local)\n        return polkit.Result.YES;\n}});\n"))?;
    let fail = |e| format!("couldn't install the helper: {e}");
    fs::create_dir_all(Path::new(HELPER).parent().unwrap()).map_err(fail)?;
    let tmp = format!("{HELPER}.new");
    fs::write(&tmp, program).map_err(fail)?;
    fs::set_permissions(&tmp, fs::Permissions::from_mode(0o755)).map_err(fail)?;
    fs::rename(&tmp, HELPER).map_err(fail)?;
    label(HELPER)
}

// ------------------------------------------------------------- going there

#[derive(Debug, PartialEq, Eq)]
struct Mount {
    target: String,
    kind: String,
    source: String,
}

/// `/run/media/me/My\040Disk`: mountinfo writes spaces and the like in octal.
fn unescape(s: &str) -> String {
    let (b, mut out, mut i) = (s.as_bytes(), Vec::new(), 0);
    while i < b.len() {
        let code = (b[i] == b'\\').then(|| s.get(i + 1..i + 4)).flatten().and_then(|o| u8::from_str_radix(o, 8).ok());
        out.push(code.unwrap_or(b[i]));
        i += if code.is_some() { 4 } else { 1 };
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Mounted partitions another system may write to while this one is asleep. This system would
/// wake with an old picture of them in memory and damage them, so they have to be let go.
fn shared(mountinfo: &str) -> Vec<Mount> {
    let mut all: Vec<Mount> = mountinfo.lines().filter_map(|l| {
        let (left, right) = l.split_once(" - ")?;
        let mut r = right.split(' ');
        let (kind, source) = (r.next()?.to_string(), unescape(r.next()?));
        let target = unescape(left.split(' ').nth(4)?);
        let foreign = matches!(kind.as_str(), "vfat" | "msdos" | "exfat" | "ntfs" | "ntfs3" | "fuseblk")
            || ["/run/media/", "/media/", "/mnt"].iter().any(|p| target.starts_with(p));
        (source.starts_with("/dev/") && target != "/" && foreign).then_some(Mount { target, kind, source })
    }).collect();
    all.reverse(); // the last mounted may sit inside an earlier one
    all
}

fn let_go() -> Res<Vec<Mount>> {
    let mut gone = Vec::new();
    for m in shared(&fs::read_to_string("/proc/self/mountinfo").unwrap_or_default()) {
        if run("umount", &["--", &m.target]).is_err() {
            take_back(&gone);
            return Err(format!("{} is in use. Close anything that is open on it, then try again.", m.target));
        }
        gone.push(m);
    }
    Ok(gone)
}

fn take_back(mounts: &[Mount]) {
    for m in mounts.iter().rev() {
        // Listed in fstab, or known to systemd; a USB disk comes back when it's next opened.
        if run("mount", &["--", &m.target]).is_err() {
            if let Ok(unit) = run("systemd-escape", &["--path", "--suffix=mount", "--", &m.target]) {
                let _ = run("systemctl", &["start", unit.trim()]);
            }
        }
    }
}

/// The firmware remembers systems long after they are deleted, so look for the file it would
/// start. `Err` means it couldn't be looked at.
fn loader_is_there(s: &systems::System) -> Res<bool> {
    let dev = systems::device(&s.part).ok_or_else(|| format!("The disk with {} isn't connected.", s.name))?;
    let file = s.loader.trim_start_matches('\\').replace('\\', "/");
    if file.split('/').any(|p| p == "..") {
        return Err("That boot entry looks wrong.".into());
    }
    // A partition that is in use can't be opened a second time as read-only: look where it is.
    let real = |p: &str| fs::canonicalize(p).ok();
    let info = fs::read_to_string("/proc/self/mountinfo").unwrap_or_default();
    let open = info.lines().find_map(|l| {
        let (left, right) = l.split_once(" - ")?;
        let left: Vec<&str> = left.split(' ').collect();
        let source = unescape(right.split(' ').nth(1)?);
        (*left.get(3)? == "/" && source.starts_with("/dev/") && real(&source) == fs::canonicalize(&dev).ok())
            .then(|| unescape(left[4]))
    });
    if let Some(dir) = open {
        return Ok(Path::new(&dir).join(file).is_file());
    }
    let point = "/run/flow-switcher-esp";
    fs::create_dir_all(point).map_err(|e| e.to_string())?;
    run("mount", &["-o", "ro", "--", dev.to_str().unwrap_or(""), point])
        .map_err(|e| format!("Couldn't look at {}'s startup files ({e}).", s.name))?;
    let there = Path::new(point).join(file).is_file();
    let _ = run("umount", &[point]);
    let _ = fs::remove_dir(point);
    Ok(there)
}

/// Prints the boot entries whose system was deleted.
fn gone() -> Res {
    for s in systems::detect(&Vars::default()) {
        if loader_is_there(&s) == Ok(false) {
            println!("{:04X} {}", s.id, s.name);
        }
    }
    Ok(())
}

fn go(id: &str, name: &str, keep: bool) -> Res {
    let id = u16::from_str_radix(id, 16).map_err(|_| "not a boot entry")?;
    let vars = Vars::default();
    // Name and number both have to match, in case the entries changed since the list was drawn.
    let target = systems::detect(&vars).into_iter().find(|s| s.id == id && s.name == name)
        .ok_or("The systems on this PC changed. Open OS Switcher again.")?;
    if keep {
        match sleep::check() {
            Ready::Yes if system_agrees() => {}
            Ready::Yes => return Err("This system says it can't save your open apps right now.".into()),
            Ready::SetUp { .. } => return Err("Switch isn't set up yet.".into()),
            Ready::No(why) => return Err(why),
        }
    }
    if !loader_is_there(&target)? {
        return Err(format!("{} is no longer on this PC: its startup files are gone.", target.name));
    }
    let mounts = if keep { let_go()? } else { Vec::new() };
    let done = vars.set_next(id).map_err(|e| format!("couldn't choose {}: {e}", target.name))
        .and_then(|()| if keep { hibernate() } else { run("systemctl", &["reboot"]).map(drop) });
    if done.is_err() {
        let _ = vars.clear_next();
    }
    take_back(&mounts);
    done
}

/// Saves everything to disk and restarts. Returns once this system is running again.
fn hibernate() -> Res {
    const UNIT: &str = "systemd-hibernate.service";
    // Restart instead of switching off: for this one time, so it lives in /run and is removed.
    write(SLEEP_CONF, "[Sleep]\nHibernateMode=reboot\n")?;
    let _ = label(Path::new(SLEEP_CONF).parent().unwrap().to_str().unwrap());
    let _ = run("systemctl", &["reset-failed", UNIT]);
    let result = run("systemctl", &["hibernate"]).map(drop).and_then(|()| {
        // The clock behind these waits stands still while the PC is away.
        let (mut started, mut idle) = (false, 0);
        loop {
            std::thread::sleep(Duration::from_millis(100));
            match run("systemctl", &["show", "--property=ActiveState", "--value", UNIT])?.trim() {
                "failed" => return Err("Couldn't save your open apps, so nothing was changed.".into()),
                "activating" | "active" | "deactivating" => started = true,
                _ if started => return Ok(()),
                _ => idle += 1,
            }
            if idle > 300 {
                return Err("Another app is stopping the PC from saving your open apps.".into());
            }
        }
    });
    let _ = fs::remove_file(SLEEP_CONF);
    result
}

// ------------------------------------------------------------- setting up

fn free(path: &str) -> u64 {
    let c = std::ffi::CString::new(path).unwrap();
    unsafe {
        let mut s: libc::statvfs = std::mem::zeroed();
        if libc::statvfs(c.as_ptr(), &mut s) == 0 { s.f_bavail * s.f_frsize } else { 0 }
    }
}

fn setup() -> Res {
    match sleep::check() {
        Ready::Yes => return Ok(()),
        Ready::No(why) => return Err(why),
        Ready::SetUp { gib } if gib > 0 => add_swap(gib)?,
        Ready::SetUp { .. } => {}
    }
    if !sleep::resumes() {
        if let Err(e) = add_resume() {
            let _ = remove_swap();
            return Err(e);
        }
    }
    if sleep::check() == Ready::Yes && system_agrees() {
        return Ok(());
    }
    Err("Everything was set up, but this system still can't save open apps.".into())
}

/// What the part of the system that does the saving says about it.
fn system_agrees() -> bool {
    run("busctl", &["call", "org.freedesktop.login1", "/org/freedesktop/login1",
                    "org.freedesktop.login1.Manager", "CanHibernate"]).is_ok_and(|a| a.contains("\"yes\""))
}

fn add_swap(gib: u64) -> Res {
    if Path::new(SWAP).exists() {
        remove_swap()?; // left over from a setup that was cut short
    }
    let kind = run("findmnt", &["-no", "FSTYPE", "--target", "/var/lib"])?;
    let kind = kind.trim();
    if !matches!(kind, "btrfs" | "ext4" | "xfs") {
        return Err(format!("This disk's format ({kind}) can't be used to save open apps."));
    }
    let need = gib * GIB;
    if free("/var/lib") < need + 5 * GIB {
        return Err(format!("There isn't enough free space. Free up {} GB and try again.",
                           (need + 5 * GIB - free("/var/lib")).div_ceil(GIB)));
    }
    let size = format!("{gib}G");
    let made = (|| {
        if kind == "btrfs" {
            // Its own subvolume, so snapshots of the system still work.
            run("btrfs", &["subvolume", "create", DIR])?;
            run("btrfs", &["filesystem", "mkswapfile", "--size", &size, SWAP])?;
        } else {
            fs::create_dir_all(DIR).map_err(|e| e.to_string())?;
            run("fallocate", &["-l", &size, SWAP])?;
            fs::set_permissions(SWAP, fs::Permissions::from_mode(0o600)).map_err(|e| e.to_string())?;
            run("mkswap", &[SWAP])?;
        }
        label(DIR)?;
        if Path::new("/sys/fs/selinux/enforce").exists() {
            run("chcon", &["-t", "swapfile_t", SWAP])?;
        }
        run("swapon", &["--priority", "0", SWAP])?;
        let old = fs::read_to_string(FSTAB).map_err(|e| format!("couldn't read {FSTAB}: {e}"))?;
        write(FSTAB, &with_swap(&old))
    })();
    if made.is_err() {
        let _ = remove_swap();
    }
    made
}

fn with_swap(fstab: &str) -> String {
    let nl = if fstab.is_empty() || fstab.ends_with('\n') { "" } else { "\n" };
    format!("{fstab}{nl}{MARK}\n{SWAP} none swap defaults,nofail,pri=0 0 0\n")
}

fn without_swap(fstab: &str) -> String {
    fstab.lines().filter(|l| *l != MARK && l.split_whitespace().next() != Some(SWAP)).map(|l| format!("{l}\n")).collect()
}

fn remove_swap() -> Res {
    if let Ok(old) = fs::read_to_string(FSTAB) {
        let new = without_swap(&old);
        if old.contains(SWAP) {
            write(FSTAB, &new)?;
        }
    }
    if !Path::new(SWAP).exists() && !Path::new(DIR).exists() {
        return Ok(());
    }
    if fs::read_to_string("/proc/swaps").unwrap_or_default().contains(SWAP) {
        run("swapoff", &[SWAP])?;
    }
    let _ = fs::remove_file(SWAP);
    if run("btrfs", &["subvolume", "delete", DIR]).is_err() {
        let _ = fs::remove_dir(DIR);
    }
    Ok(())
}

/// Rebuilds what starts this system so that it can bring saved apps back, and checks the result.
/// If anything is off, the change is taken out again and the files are rebuilt as they were.
fn add_resume() -> Res {
    let undo = |file: &str, why: String| {
        let _ = fs::remove_file(file);
        let back = rebuild();
        Err(match back {
            Ok(()) => format!("{why} Nothing was changed."),
            Err(e) => format!("{why} The startup files couldn't be rebuilt either ({e}). Don't restart before fixing that."),
        })
    };
    if Path::new("/etc/mkinitcpio.conf").exists() {
        write(HOOK_FILE, MKINITCPIO)?;
        if let Err(e) = rebuild() {
            return undo(HOOK_FILE, format!("Couldn't rebuild the startup files ({e})."));
        }
        let presets = fs::read_dir("/etc/mkinitcpio.d").into_iter().flatten().flatten()
            .filter_map(|f| fs::read_to_string(f.path()).ok()).collect::<Vec<_>>().join("\n");
        let images = startup_files(&presets);
        let good = !images.is_empty() && images.iter().all(|p| run("lsinitcpio", &["-l", p])
            .is_ok_and(|l| l.contains("systemd-hibernate-resume")));
        if !good {
            return undo(HOOK_FILE, "Couldn't confirm that this system can bring your apps back.".into());
        }
        return Ok(());
    }
    if Path::new("/usr/lib/dracut").exists() {
        write(DRACUT_FILE, "# Written by OS Switcher\nadd_dracutmodules+=\" resume \"\n")?;
        if let Err(e) = rebuild() {
            return undo(DRACUT_FILE, format!("Couldn't rebuild the startup files ({e})."));
        }
        return Ok(());
    }
    Err("OS Switcher doesn't know how this system starts, so it can't set up Switch.".into())
}

/// The files mkinitcpio builds, from its presets. The fallback ones are never started by default.
fn startup_files(presets: &str) -> Vec<String> {
    presets.lines().filter_map(|l| {
        let (key, value) = l.trim().split_once('=')?;
        let ours = !key.starts_with(['#', 'f']) && (key.ends_with("_image") || key.ends_with("_uki"));
        ours.then(|| value.trim_matches(['"', '\'']).to_string())
    }).collect()
}

/// mkinitcpio reads this after its own settings; it is a shell script by design.
const MKINITCPIO: &str = r#"# Written by OS Switcher: lets this system bring back apps it saved to disk.
if [[ " ${HOOKS[*]} " != *" systemd "* && " ${HOOKS[*]} " != *" resume "* ]]; then
    _flow_hooks=()
    for _flow_hook in "${HOOKS[@]}"; do
        [[ $_flow_hook == filesystems ]] && _flow_hooks+=(resume)
        _flow_hooks+=("$_flow_hook")
    done
    HOOKS=("${_flow_hooks[@]}")
    unset _flow_hooks _flow_hook
fi
"#;

fn rebuild() -> Res {
    if Path::new("/etc/mkinitcpio.conf").exists() {
        run("mkinitcpio", &["-P"]).map(drop)
    } else {
        run("dracut", &["--force", "--regenerate-all"]).map(drop)
    }
}

fn remove() -> Res {
    remove_swap()?;
    let mut changed = false;
    for f in [HOOK_FILE, DRACUT_FILE] {
        changed |= fs::remove_file(f).is_ok();
    }
    if changed {
        rebuild()?;
    }
    for f in [RULE, HELPER] {
        let _ = fs::remove_file(f);
    }
    Ok(())
}

fn main() -> ExitCode {
    // pkexec clears the environment; sudo may not. Only system tools are ever run.
    std::env::set_var("PATH", "/usr/local/sbin:/usr/sbin:/usr/bin:/sbin:/bin");
    std::env::set_var("LC_ALL", "C");
    let args: Vec<String> = std::env::args().skip(1).collect();
    if unsafe { libc::geteuid() } != 0 {
        eprintln!("This part of OS Switcher has to run as root.");
        return ExitCode::FAILURE;
    }
    let result = match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["allow"] => allow(),
        ["restart", id, name] => go(id, name, false),
        ["switch", id, name] => go(id, name, true),
        ["gone"] => gone(),
        ["setup"] => setup(),
        ["remove"] => remove(),
        _ => Err("usage: flow-switcher-helper allow | restart ID NAME | switch ID NAME | gone | setup | remove".into()),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_disks_other_systems_write_to() {
        let info = "22 1 0:21 / / rw - btrfs /dev/nvme0n1p2 rw\n\
                    30 22 0:21 /home /home rw - btrfs /dev/nvme0n1p2 rw\n\
                    40 22 8:1 / /boot rw - vfat /dev/sda1 rw\n\
                    41 40 8:2 / /boot/efi rw - vfat /dev/sda2 rw\n\
                    50 22 8:3 / /run/media/me/My\\040Disk rw - ext4 /dev/sda3 rw\n\
                    60 22 0:5 / /mnt/net rw - nfs server:/x rw\n";
        let got: Vec<String> = shared(info).into_iter().map(|m| m.target).collect();
        assert_eq!(got, ["/run/media/me/My Disk", "/boot/efi", "/boot"]);
    }

    #[test]
    fn finds_the_startup_files() {
        let preset = "PRESETS=('default' 'fallback')\nALL_kver=\"/boot/vmlinuz-linux\"\n\
                      default_image=\"/boot/initramfs-linux.img\"\n#default_uki=\"/efi/EFI/Linux/arch.efi\"\n\
                      fallback_image=\"/boot/initramfs-linux-fallback.img\"\n";
        assert_eq!(startup_files(preset), ["/boot/initramfs-linux.img"]);
        assert_eq!(startup_files("default_uki='/efi/EFI/Linux/arch.efi'"), ["/efi/EFI/Linux/arch.efi"]);
    }

    #[test]
    fn adds_the_resume_step_once() {
        let hooks = |start: &str| {
            let script = format!("HOOKS=({start})\n{MKINITCPIO}\necho \"${{HOOKS[*]}}\"");
            let out = Command::new("bash").args(["-euc", &script]).output().unwrap();
            String::from_utf8(out.stdout).unwrap().trim().to_string()
        };
        assert_eq!(hooks("base udev block filesystems fsck"), "base udev block resume filesystems fsck");
        assert_eq!(hooks("base udev resume filesystems"), "base udev resume filesystems");
        assert_eq!(hooks("base systemd block filesystems"), "base systemd block filesystems");
    }

    #[test]
    fn fstab_goes_back_to_what_it_was() {
        let old = "UUID=1 / btrfs defaults 0 0\n# mine\n";
        assert_eq!(without_swap(&with_swap(old)), old);
        assert_eq!(without_swap(&with_swap("UUID=1 / ext4 rw 0 1")), "UUID=1 / ext4 rw 0 1\n");
    }
}
