//! The ASRock Polychrome USB RGB controller (USB 26ce:01a2, "ASRock LED Controller").
//!
//! It speaks 64-byte HID reports. Every request is answered by one 64-byte reply.
//! This module only ever *reads* the controller's configuration and *sets zones*
//! (mode, colour, speed); it never rewrites the controller's own tables (LED counts,
//! red/green order), so the board's setup can't be changed by accident.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::os::unix::io::AsRawFd;
use std::path::PathBuf;
use std::time::Duration;

const HID_ID: &str = "000026CE:000001A2";

const CMD_SET_ZONE: u8 = 0x10;
const CMD_READ_ZONE: u8 = 0x11;
const CMD_READ_TABLE: u8 = 0x14;
const TABLE_ZONES_PRESENT: u8 = 0x01;
const TABLE_LED_COUNTS: u8 = 0x02;
const TABLE_RG_ORDER: u8 = 0x03;
const NO_ZONE: u8 = 0x1E;

/// Zone names, by the controller's zone number.
pub const ZONE_NAMES: [&str; 8] = [
    "RGB header 1",
    "RGB header 2",
    "ARGB header 1",
    "ARGB header 2",
    "Chipset",
    "I/O cover",
    "Board accent",
    "ARGB header 3",
];

/// One lighting effect the controller can run by itself.
pub struct Mode {
    pub value: u8,
    pub name: &'static str,
    pub colour: bool,
    pub speed: bool,
}

pub const MODES: &[Mode] = &[
    Mode { value: 0x00, name: "Off", colour: false, speed: false },
    Mode { value: 0x01, name: "Static", colour: true, speed: false },
    Mode { value: 0x02, name: "Breathing", colour: true, speed: true },
    Mode { value: 0x03, name: "Flash", colour: true, speed: true },
    Mode { value: 0x04, name: "Colour cycle", colour: false, speed: true },
    Mode { value: 0x05, name: "Random", colour: false, speed: true },
    Mode { value: 0x07, name: "Wave", colour: false, speed: true },
    Mode { value: 0x08, name: "Spring", colour: false, speed: true },
    Mode { value: 0x09, name: "Stack", colour: false, speed: true },
    Mode { value: 0x0A, name: "Cram", colour: false, speed: true },
    Mode { value: 0x0B, name: "Scan", colour: false, speed: true },
    Mode { value: 0x0C, name: "Neon", colour: false, speed: false },
    Mode { value: 0x0D, name: "Water", colour: false, speed: true },
    Mode { value: 0x0E, name: "Rainbow", colour: false, speed: true },
];

pub fn mode_index(value: u8) -> usize {
    MODES.iter().position(|m| m.value == value).unwrap_or(1)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ZoneState {
    pub mode: u8,
    pub rgb: [u8; 3],
    /// 0x00 is fastest, 0xFF slowest.
    pub speed: u8,
}

impl Default for ZoneState {
    fn default() -> Self {
        ZoneState { mode: 0x01, rgb: [0x3A, 0x7B, 0xFF], speed: 0xE0 }
    }
}

#[derive(Clone, Debug)]
pub struct Zone {
    pub index: u8,
    pub leds: u8,
    /// The controller wants this zone's colour as R,G,B (otherwise G,R,B).
    pub rgb_order: bool,
}

impl Zone {
    pub fn name(&self) -> &'static str {
        ZONE_NAMES[self.index as usize]
    }
}

pub enum FindError {
    NotFound,
    NoPermission(PathBuf),
    Other(String),
}

/// The /dev/hidraw node of the controller, if it is plugged in.
pub fn find() -> Option<PathBuf> {
    let mut nodes: Vec<_> = fs::read_dir("/sys/class/hidraw").ok()?.flatten().collect();
    nodes.sort_by_key(|e| e.file_name());
    for e in nodes {
        let uevent = fs::read_to_string(e.path().join("device/uevent")).unwrap_or_default();
        if uevent.lines().any(|l| l.ends_with(HID_ID) && l.starts_with("HID_ID=")) {
            return Some(PathBuf::from("/dev").join(e.file_name()));
        }
    }
    None
}

pub struct Controller {
    file: File,
    pub path: PathBuf,
    pub zones: Vec<Zone>,
    /// The raw replies to the three table reads, for --probe.
    pub raw_tables: Vec<[u8; 64]>,
}

impl Controller {
    pub fn open() -> Result<Controller, FindError> {
        let path = find().ok_or(FindError::NotFound)?;
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .custom_flags(libc::O_NONBLOCK)
            .open(&path)
            .map_err(|e| match e.kind() {
                io::ErrorKind::PermissionDenied => FindError::NoPermission(path.clone()),
                _ => FindError::Other(format!("{}: {}", path.display(), e)),
            })?;
        let mut c = Controller { file, path, zones: Vec::new(), raw_tables: Vec::new() };
        c.read_zones().map_err(|e| FindError::Other(format!("reading the controller: {}", e)))?;
        Ok(c)
    }

    /// Send one request (up to 63 bytes after the command) and return the controller's reply.
    fn request(&mut self, body: &[u8]) -> io::Result<[u8; 64]> {
        // Throw away anything left over from an earlier request.
        let mut junk = [0u8; 64];
        while self.file.read(&mut junk).is_ok() {}
        // hidraw: the first byte is the report number (0: this device doesn't use them).
        let mut out = [0u8; 65];
        out[1..1 + body.len()].copy_from_slice(body);
        self.file.write_all(&out)?;
        let mut pfd = libc::pollfd { fd: self.file.as_raw_fd(), events: libc::POLLIN, revents: 0 };
        // SAFETY: one valid pollfd, for the duration of the call.
        let n = unsafe { libc::poll(&mut pfd, 1, 1000) };
        if n <= 0 {
            return Err(io::Error::new(io::ErrorKind::TimedOut, "the RGB controller didn't answer"));
        }
        let mut reply = [0u8; 64];
        self.file.read(&mut reply)?;
        Ok(reply)
    }

    fn read_table(&mut self, table: u8) -> io::Result<[u8; 64]> {
        let r = self.request(&[CMD_READ_TABLE, 0x00, table])?;
        self.raw_tables.push(r);
        Ok(r)
    }

    fn read_zones(&mut self) -> io::Result<()> {
        let counts = self.read_table(TABLE_LED_COUNTS)?;
        let order = self.read_table(TABLE_RG_ORDER)?[4];
        let present = self.read_table(TABLE_ZONES_PRESENT)?[4];
        self.zones = (0..8u8)
            .filter(|&i| counts[4 + i as usize] != NO_ZONE && present & (1 << i) != 0)
            .map(|i| Zone { index: i, leds: counts[4 + i as usize], rgb_order: order & (1 << i) != 0 })
            .collect();
        Ok(())
    }

    pub fn read_state(&mut self, zone: &Zone) -> io::Result<ZoneState> {
        let r = self.request(&[CMD_READ_ZONE, 0x00, zone.index])?;
        let (a, b) = (r[5], r[6]);
        let (red, green) = if zone.rgb_order { (a, b) } else { (b, a) };
        Ok(ZoneState { mode: r[4], rgb: [red, green, r[7]], speed: r[8] })
    }

    pub fn set(&mut self, zone: &Zone, s: &ZoneState) -> io::Result<()> {
        let [red, green, blue] = s.rgb;
        let (a, b) = if zone.rgb_order { (red, green) } else { (green, red) };
        self.request(&[CMD_SET_ZONE, 0x00, zone.index, s.mode, a, b, blue, s.speed, 0xFF])?;
        // The controller needs a moment between zones.
        std::thread::sleep(Duration::from_millis(5));
        Ok(())
    }
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{:02x}", b)).collect::<Vec<_>>().join(" ")
}
