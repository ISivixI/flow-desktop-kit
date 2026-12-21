//! UEFI boot variables, as efivarfs shows them.

use std::io;
use std::path::PathBuf;

const GLOBAL: &str = "8be4df61-93ca-11d2-aa0d-00e098032b8c";
/// Non-volatile, boot service and runtime access: how the firmware keeps boot variables.
const ATTRS: [u8; 4] = [7, 0, 0, 0];

/// One Boot#### entry that starts a file on a disk.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub id: u16,
    pub active: bool,
    pub name: String,
    /// The GPT id of the EFI partition, lower case.
    pub part: String,
    /// Such as `\EFI\fedora\shimx64.efi`.
    pub loader: String,
}

pub struct Vars(PathBuf);

impl Default for Vars {
    fn default() -> Self {
        Vars("/sys/firmware/efi/efivars".into())
    }
}

impl Vars {
    pub fn at(dir: impl Into<PathBuf>) -> Self {
        Vars(dir.into())
    }

    pub fn exists(&self) -> bool {
        self.path("BootOrder").exists()
    }

    fn path(&self, name: &str) -> PathBuf {
        self.0.join(format!("{name}-{GLOBAL}"))
    }

    fn read(&self, name: &str) -> Option<Vec<u8>> {
        let raw = std::fs::read(self.path(name)).ok()?;
        raw.get(4..).map(<[u8]>::to_vec)
    }

    fn numbers(&self, name: &str) -> Vec<u16> {
        self.read(name).unwrap_or_default().chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]])).collect()
    }

    pub fn current(&self) -> Option<u16> {
        self.numbers("BootCurrent").first().copied()
    }

    pub fn next(&self) -> Option<u16> {
        self.numbers("BootNext").first().copied()
    }

    /// Every entry that starts a file on a disk: boot order first, then the rest.
    pub fn entries(&self) -> Vec<Entry> {
        let mut ids = self.numbers("BootOrder");
        let mut others: Vec<u16> = std::fs::read_dir(&self.0).into_iter().flatten().flatten()
            .filter_map(|f| entry_id(f.file_name().to_str()?))
            .collect();
        others.sort_unstable();
        ids.extend(others);
        let mut seen = std::collections::BTreeSet::new();
        ids.into_iter().filter(|id| seen.insert(*id))
            .filter_map(|id| parse(id, &self.read(&format!("Boot{id:04X}"))?))
            .collect()
    }

    /// Start this entry next time, once. Read back, because some firmware only pretends.
    pub fn set_next(&self, id: u16) -> io::Result<()> {
        let mut raw = ATTRS.to_vec();
        raw.extend(id.to_le_bytes());
        // efivarfs wants the attributes and the value in one write.
        std::fs::write(self.path("BootNext"), &raw)?;
        if self.next() == Some(id) {
            Ok(())
        } else {
            Err(io::Error::other("the motherboard didn't keep the choice"))
        }
    }

    pub fn clear_next(&self) -> io::Result<()> {
        match std::fs::remove_file(self.path("BootNext")) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    }
}

fn entry_id(file: &str) -> Option<u16> {
    let hex = file.strip_prefix("Boot")?.strip_suffix(GLOBAL)?.strip_suffix('-')?;
    (hex.len() == 4).then(|| u16::from_str_radix(hex, 16).ok())?
}

fn utf16(b: &[u8]) -> String {
    let units: Vec<u16> = b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]]))
        .take_while(|c| *c != 0).collect();
    String::from_utf16_lossy(&units)
}

/// GPT ids are stored with their first three groups byte-swapped.
fn guid(b: &[u8]) -> String {
    let h = |r: &[usize]| r.iter().map(|i| format!("{:02x}", b[*i])).collect::<String>();
    format!("{}-{}-{}-{}-{}", h(&[3, 2, 1, 0]), h(&[5, 4]), h(&[7, 6]), h(&[8, 9]), h(&[10, 11, 12, 13, 14, 15]))
}

/// An EFI_LOAD_OPTION. `None` for anything that isn't a file on a GPT disk (network boot,
/// firmware menus) or doesn't add up.
pub fn parse(id: u16, raw: &[u8]) -> Option<Entry> {
    let attrs = u32::from_le_bytes(raw.get(..4)?.try_into().ok()?);
    let path_len = u16::from_le_bytes(raw.get(4..6)?.try_into().ok()?) as usize;
    let name_len = raw.get(6..)?.chunks_exact(2).position(|c| c == [0, 0])? * 2;
    let name = utf16(&raw[6..6 + name_len]);
    let mut nodes = raw.get(6 + name_len + 2..)?.get(..path_len)?;
    let (mut part, mut loader) = (None, String::new());
    while nodes.len() >= 4 {
        let len = u16::from_le_bytes([nodes[2], nodes[3]]) as usize;
        let body = nodes.get(4..len)?;
        match (nodes[0], nodes[1]) {
            (4, 1) if body.len() >= 38 && body[37] == 2 => part = Some(guid(&body[20..36])),
            (4, 4) => loader.push_str(&utf16(body)),
            (0x7f, 0xff) => break, // end of the path; anything after it is an alternative
            _ => {}
        }
        nodes = &nodes[len..];
    }
    let loader = loader.replace('/', "\\").replace("\\\\", "\\");
    if loader.is_empty() {
        return None;
    }
    Some(Entry { id, active: attrs & 1 != 0, name, part: part?, loader })
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn option(attrs: u32, name: &str, part: [u8; 16], loader: &str) -> Vec<u8> {
        let wide = |s: &str| s.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect::<Vec<u8>>();
        let mut hd = vec![4, 1, 42, 0];
        hd.extend([0; 20]);
        hd.extend(part);
        hd.extend([2, 2]);
        let file = wide(loader);
        let mut path = hd;
        path.extend([4, 4]);
        path.extend((file.len() as u16 + 4).to_le_bytes());
        path.extend(file);
        path.extend([0x7f, 0xff, 4, 0]);
        let mut raw = attrs.to_le_bytes().to_vec();
        raw.extend((path.len() as u16).to_le_bytes());
        raw.extend(wide(name));
        raw.extend(path);
        raw
    }

    #[test]
    fn reads_an_entry() {
        let part = [0x33, 0x22, 0x11, 0x00, 0x55, 0x44, 0x77, 0x66, 0x88, 0x99, 1, 2, 3, 4, 5, 6];
        let e = parse(1, &option(1, "Fedora", part, "\\EFI\\fedora\\shimx64.efi")).unwrap();
        assert_eq!(e, Entry { id: 1, active: true, name: "Fedora".into(),
            part: "00112233-4455-6677-8899-010203040506".into(), loader: "\\EFI\\fedora\\shimx64.efi".into() });
    }

    #[test]
    fn broken_entries_are_ignored() {
        let good = option(1, "Fedora", [1; 16], "\\EFI\\fedora\\shimx64.efi");
        for n in 0..good.len() - 4 {
            assert_eq!(parse(1, &good[..n]), None, "cut at {n}");
        }
        // A zero-length node must not loop forever.
        let mut bad = good.clone();
        let at = 6 + "Fedora".len() * 2 + 2;
        bad[at + 2] = 0;
        assert_eq!(parse(1, &bad), None);
    }

    #[test]
    fn next_is_set_and_cleared() {
        let dir = std::env::temp_dir().join(format!("flow-switcher-vars-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let v = Vars::at(&dir);
        assert!(v.clear_next().is_ok());
        v.set_next(0x1a).unwrap();
        assert_eq!(std::fs::read(v.path("BootNext")).unwrap(), [7, 0, 0, 0, 0x1a, 0]);
        v.clear_next().unwrap();
        assert_eq!(v.next(), None);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
