//! OS Switcher for Flow OS: go straight to another system on this PC, with no boot menu.
//!
//!   flow-switcher                 open the app
//!   flow-switcher --switch ID     save the open apps and go to that system (the top bar uses this)
//!   flow-switcher --ask ID        ask before restarting into that system
//!   flow-switcher --list          show the systems on this PC
//!   flow-switcher --json          the same, for the top bar

mod marks;
mod ui;

use flow_switcher::efi::Vars;
use flow_switcher::sleep::{self, Ready};
use flow_switcher::systems::{self, System};
use std::path::PathBuf;
use std::process::ExitCode;

pub struct Pc {
    /// The running system's logo and name.
    pub here: (String, String),
    pub disk: String,
    pub others: Vec<System>,
    pub ready: Ready,
    /// Started the modern way (UEFI). Without it there is no next-start choice to make.
    pub uefi: bool,
}

impl Pc {
    pub fn look() -> Pc {
        #[cfg(debug_assertions)]
        if let Ok(v) = std::env::var("FLOW_SWITCHER_DEMO") {
            return demo(&v);
        }
        let vars = Vars::default();
        let gone = std::fs::read_to_string(gone_file()).unwrap_or_default();
        let others = systems::detect(&vars).into_iter()
            .filter(|s| !gone.lines().any(|l| l == format!("{:04X} {}", s.id, s.name))).collect();
        Pc { here: systems::here(), disk: systems::root_disk(), others,
             ready: sleep::check(), uefi: vars.exists() }
    }
}

/// Testing aid: a made-up PC, for pictures of the window.
#[cfg(debug_assertions)]
fn demo(which: &str) -> Pc {
    let s = |id, kind: &str, name: &str, disk: &str| System { id, kind: kind.into(), name: name.into(),
        disk: disk.into(), part: String::new(), loader: String::new() };
    let mut others = vec![s(0, "windows", "Windows", "WDC 512 GB"), s(1, "fedora", "Fedora Linux", "Kingston 1 TB"),
                          s(3, "bazzite", "Bazzite", "Kingston 1 TB")];
    if which == "none" {
        others.clear();
    }
    let ready = match which {
        "setup" => Ready::SetUp { gib: 32 },
        "locked" => Ready::No("Secure Boot is on, and Linux can't save your open apps while it is.".into()),
        _ => Ready::Yes,
    };
    Pc { here: ("flow".into(), "Flow OS".into()), disk: "Kingston 1 TB".into(), others, ready, uefi: which != "bios" }
}

fn cache() -> PathBuf {
    std::env::var_os("XDG_CACHE_HOME").map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".cache"))
        .join("flow-switcher")
}

/// Deleted systems the firmware still lists, as the helper last found them. Only root may look.
pub fn gone_file() -> PathBuf {
    cache().join("gone")
}

/// The logo as a file, for the top bar.
fn mark_file(kind: &str, name: &str) -> Option<String> {
    let base = cache();
    std::fs::create_dir_all(&base).ok()?;
    let key: String = name.chars().filter(|c| c.is_alphanumeric()).collect();
    let path = base.join(format!("{key}.svg"));
    std::fs::write(&path, marks::svg(kind, name, 60)).ok()?;
    path.to_str().map(str::to_string)
}

fn json(pc: &Pc) -> String {
    serde_json::json!({
        "here": pc.here.1,
        "can_switch": pc.ready == Ready::Yes,
        "systems": pc.others.iter().map(|s| serde_json::json!({
            "id": format!("{:04X}", s.id), "name": s.name, "disk": s.disk, "icon": mark_file(&s.kind, &s.name),
        })).collect::<Vec<_>>(),
    }).to_string()
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let id = args.get(1).and_then(|a| u16::from_str_radix(a, 16).ok());
    match (args.first().map(String::as_str), id) {
        (None, _) => ui::run(ui::Start::Window),
        (Some("--switch"), Some(id)) => ui::run(ui::Start::Switch(id)),
        (Some("--ask"), Some(id)) => ui::run(ui::Start::Ask(id)),
        (Some("--json"), _) => {
            println!("{}", json(&Pc::look()));
            ExitCode::SUCCESS
        }
        (Some("--list"), _) => {
            let pc = Pc::look();
            println!("{:<6}{:<24}{}   running now", "", pc.here.1, pc.disk);
            for s in &pc.others {
                println!("{:04X}  {:<24}{}", s.id, s.name, s.disk);
            }
            println!("Switch: {}", match &pc.ready {
                Ready::Yes => "ready".to_string(),
                Ready::SetUp { gib: 0 } => "needs setting up".into(),
                Ready::SetUp { gib } => format!("needs setting up, with {gib} GB of disk space"),
                Ready::No(why) => why.clone(),
            });
            ExitCode::SUCCESS
        }
        _ => {
            println!("flow-switcher              open OS Switcher\nflow-switcher --list       show the systems on this PC\n\
                      flow-switcher --switch ID  save your open apps and go to that system\n\
                      flow-switcher --ask ID     ask before restarting into that system");
            if args[0] == "--help" || args[0] == "-h" { ExitCode::SUCCESS } else { ExitCode::FAILURE }
        }
    }
}
