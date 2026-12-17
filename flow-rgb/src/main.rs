//! RGB Lighting for Flow OS: control the fans and LED strips on an ASRock motherboard's
//! RGB headers (ASRock Polychrome USB controller).
//!
//!   flow-rgb                         open the app
//!   flow-rgb --probe                 show the controller, its zones and what they're set to
//!   flow-rgb --set ZONE MODE [RRGGBB] [SPEED]
//!                                    set one zone (or "all"); MODE by name, e.g. static
//!   flow-rgb --restore               put your saved lighting back (runs at sign-in)

mod device;
mod settings;
mod ui;

use device::{Controller, FindError, ZoneState, MODES};
use std::process::ExitCode;

fn open_or_explain() -> Option<Controller> {
    match Controller::open() {
        Ok(c) => Some(c),
        Err(FindError::NotFound) => {
            eprintln!("No ASRock RGB controller (USB 26ce:01a2) found.");
            None
        }
        Err(FindError::NoPermission(p)) => {
            eprintln!("Not allowed to open {}. Open RGB Lighting and choose \"Allow access\".", p.display());
            None
        }
        Err(FindError::Other(e)) => {
            eprintln!("{}", e);
            None
        }
    }
}

fn probe() -> ExitCode {
    let Some(mut c) = open_or_explain() else { return ExitCode::FAILURE };
    println!("controller: {}", c.path.display());
    for (name, raw) in ["LED counts", "R/G order", "zones present"].iter().zip(c.raw_tables.clone()) {
        println!("  {:<14} {}", name, device::hex(&raw[..16]));
    }
    for z in c.zones.clone() {
        match c.read_state(&z) {
            Ok(s) => println!(
                "zone {} {:<14} leds={:<3} rgb_order={:<5} mode={:#04x} ({}) colour=#{:02x}{:02x}{:02x} speed={:#04x}",
                z.index, z.name(), z.leds, z.rgb_order, s.mode,
                MODES.get(device::mode_index(s.mode)).map(|m| m.name).unwrap_or("?"),
                s.rgb[0], s.rgb[1], s.rgb[2], s.speed),
            Err(e) => println!("zone {} {}: {}", z.index, z.name(), e),
        }
    }
    ExitCode::SUCCESS
}

fn parse_rgb(s: &str) -> Option<[u8; 3]> {
    let s = s.trim_start_matches('#');
    if s.len() != 6 {
        return None;
    }
    let v = u32::from_str_radix(s, 16).ok()?;
    Some([(v >> 16) as u8, (v >> 8) as u8, v as u8])
}

fn set(args: &[String]) -> ExitCode {
    let usage = || {
        eprintln!("usage: flow-rgb --set ZONE|all MODE [RRGGBB] [SPEED 0-255]");
        eprintln!("modes: {}", MODES.iter().map(|m| m.name.to_lowercase().replace(' ', "-"))
            .collect::<Vec<_>>().join(", "));
        ExitCode::FAILURE
    };
    if args.len() < 2 {
        return usage();
    }
    let Some(mode) = MODES.iter().find(|m| m.name.to_lowercase().replace(' ', "-") == args[1].to_lowercase())
    else { return usage() };
    let mut s = ZoneState { mode: mode.value, ..ZoneState::default() };
    if let Some(c) = args.get(2) {
        let Some(rgb) = parse_rgb(c) else { return usage() };
        s.rgb = rgb;
    }
    if let Some(sp) = args.get(3) {
        let Ok(v) = sp.parse() else { return usage() };
        s.speed = v;
    }
    let Some(mut c) = open_or_explain() else { return ExitCode::FAILURE };
    let zones: Vec<_> = c.zones.iter().filter(|z| args[0] == "all" || args[0] == z.index.to_string())
        .cloned().collect();
    if zones.is_empty() {
        eprintln!("No zone {}. Zones: {}", args[0],
                  c.zones.iter().map(|z| format!("{} ({})", z.index, z.name())).collect::<Vec<_>>().join(", "));
        return ExitCode::FAILURE;
    }
    // Keep the saved lighting (what comes back at sign-in and what the app shows) in step.
    let mut saved = settings::Settings::load().unwrap_or(settings::Settings { sync: true, ..Default::default() });
    if args[0] != "all" {
        saved.sync = false;
    }
    for z in zones {
        if let Err(e) = c.set(&z, &s) {
            eprintln!("zone {}: {}", z.index, e);
            return ExitCode::FAILURE;
        }
        saved.zones.insert(z.index, s.into());
        println!("zone {} ({}) set to {}", z.index, z.name(), mode.name);
    }
    if let Err(e) = saved.save() {
        eprintln!("couldn't save: {}", e);
    }
    ExitCode::SUCCESS
}

fn restore() -> ExitCode {
    let Some(saved) = settings::Settings::load() else { return ExitCode::SUCCESS };
    // At sign-in the controller can take a moment to appear.
    for _ in 0..20 {
        if device::find().is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
    let Some(mut c) = open_or_explain() else { return ExitCode::FAILURE };
    for z in c.zones.clone() {
        if let Some(s) = saved.zones.get(&z.index) {
            let _ = c.set(&z, &ZoneState::from(*s));
        }
    }
    ExitCode::SUCCESS
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("--probe") => probe(),
        Some("--set") => set(&args[1..]),
        Some("--restore") => restore(),
        Some("--help") | Some("-h") => {
            println!("flow-rgb            open RGB Lighting\nflow-rgb --probe    show the controller and zones\n\
                      flow-rgb --set ZONE|all MODE [RRGGBB] [SPEED]\nflow-rgb --restore  put saved lighting back");
            ExitCode::SUCCESS
        }
        _ => ui::run(),
    }
}
