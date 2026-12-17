//! The RGB Lighting window (GTK 4 + libadwaita), in the style of the other Flow Desktop Kit apps.

use crate::device::{self, Controller, FindError, ZoneState, MODES};
use crate::settings::{Saved, Settings};
use adw::prelude::*;
use gtk::{gdk, gio, glib};
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::process::ExitCode;
use std::rc::Rc;
use std::time::Duration;

const APP_ID: &str = "org.flowos.RGB";

/// Lets the signed-in user (not every account) use the controller: systemd's "uaccess".
const UDEV_RULE: &str = "SUBSYSTEM==\"hidraw\", ATTRS{idVendor}==\"26ce\", ATTRS{idProduct}==\"01a2\", TAG+=\"uaccess\"";
const UDEV_FILE: &str = "/etc/udev/rules.d/60-flow-rgb.rules";

const SWATCHES: [[u8; 3]; 9] = [
    [0x3A, 0x7B, 0xFF], [0x21, 0xC7, 0xC7], [0x2E, 0xC2, 0x7E], [0xF5, 0xC2, 0x11], [0xFF, 0x78, 0x00],
    [0xFF, 0x2A, 0x2A], [0xFF, 0x4F, 0xB0], [0x9B, 0x4D, 0xFF], [0xFF, 0xFF, 0xFF],
];

const CSS: &str = "
.swatch { min-width: 22px; min-height: 22px; padding: 0; border-radius: 99px;
          box-shadow: inset 0 0 0 1px alpha(black, 0.15); }
.swatch:hover { box-shadow: 0 0 0 2px alpha(currentColor, 0.35); }
.sw-0 { background: #3a7bff; } .sw-1 { background: #21c7c7; } .sw-2 { background: #2ec27e; }
.sw-3 { background: #f5c211; } .sw-4 { background: #ff7800; } .sw-5 { background: #ff2a2a; }
.sw-6 { background: #ff4fb0; } .sw-7 { background: #9b4dff; } .sw-8 { background: #ffffff; }
.speed-label { font-size: 9pt; }
";

#[derive(Default)]
struct State {
    /// "Allow access" already ran in this session.
    asked: bool,
    ctl: Option<Controller>,
    states: BTreeMap<u8, ZoneState>,
    sync: bool,
    dirty: BTreeSet<u8>,
    flush: Option<glib::SourceId>,
}

struct Ui {
    view: adw::ToolbarView,
    toasts: adw::ToastOverlay,
    st: RefCell<State>,
}

pub fn run() -> ExitCode {
    let app = adw::Application::builder().application_id(APP_ID).build();
    app.connect_startup(|_| {
        let css = gtk::CssProvider::new();
        css.load_from_string(CSS);
        gtk::style_context_add_provider_for_display(
            &gdk::Display::default().expect("a display"), &css, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION);
    });
    app.connect_activate(|app| {
        if let Some(w) = app.active_window() {
            w.present();
            return;
        }
        let win = adw::ApplicationWindow::builder()
            .application(app).title("RGB Lighting").default_width(560).default_height(780).build();
        let view = adw::ToolbarView::new();
        view.add_top_bar(&adw::HeaderBar::new());
        let toasts = adw::ToastOverlay::new();
        toasts.set_child(Some(&view));
        win.set_content(Some(&toasts));
        let ui = Rc::new(Ui { view, toasts, st: RefCell::new(State::default()) });
        refresh(&ui);
        win.present();
        if let Ok(path) = std::env::var("FLOW_RGB_SNAPSHOT") {
            // Testing aid: save a picture of the window, then quit.
            let w = win.clone();
            glib::timeout_add_local_once(Duration::from_millis(1500), move || {
                let paintable = gtk::WidgetPaintable::new(Some(&w));
                let snap = gtk::Snapshot::new();
                paintable.snapshot(&snap, w.width() as f64, w.height() as f64);
                if let (Some(node), Some(r)) = (snap.to_node(), w.native().and_then(|n| n.renderer())) {
                    let _ = r.render_texture(&node, None).save_to_png(&path);
                }
                w.close();
            });
        }
    });
    let code = app.run_with_args(&[] as &[&str]);
    ExitCode::from(code.get() as u8)
}

fn toast(ui: &Ui, text: &str) {
    ui.toasts.add_toast(adw::Toast::new(&glib::markup_escape_text(text)));
}

fn status(ui: &Rc<Ui>, icon: &str, title: &str, text: &str, button: Option<(&str, Box<dyn Fn()>)>) {
    let page = adw::StatusPage::builder().icon_name(icon).title(title).description(text).build();
    if let Some((label, action)) = button {
        let b = gtk::Button::builder().label(label).halign(gtk::Align::Center)
            .css_classes(["pill", "suggested-action"]).build();
        b.connect_clicked(move |_| action());
        page.set_child(Some(&b));
    }
    ui.view.set_content(Some(&page));
}

/// Find and open the controller, and show the right page.
fn refresh(ui: &Rc<Ui>) {
    match Controller::open() {
        Ok(ctl) => show_controls(ui, ctl),
        Err(FindError::NotFound) => {
            let u = ui.clone();
            status(ui, "display-brightness-symbolic", "No RGB controller found",
                   "RGB Lighting works with ASRock motherboards that have a Polychrome RGB controller \
                    (USB 26ce:01a2). If yours has one, check that its lighting is enabled in the BIOS.",
                   Some(("Look again", Box::new(move || refresh(&u)))));
        }
        Err(FindError::NoPermission(_)) if ui.st.borrow().asked => {
            let u = ui.clone();
            status(ui, "system-reboot-symbolic", "Restart to finish",
                   "Access is set up, but this session hasn't picked it up yet. \
                    After you restart your PC, RGB Lighting can change your lights.",
                   Some(("Look again", Box::new(move || refresh(&u)))));
        }
        Err(FindError::NoPermission(_)) => {
            let u = ui.clone();
            status(ui, "changes-allow-symbolic", "Allow RGB Lighting to change your lights",
                   "Linux lets only the system talk to the motherboard's lighting until you allow it. \
                    This is needed once; you'll be asked for your password.",
                   Some(("Allow access", Box::new(move || allow_access(&u)))));
        }
        Err(FindError::Other(e)) => {
            let u = ui.clone();
            status(ui, "dialog-warning-symbolic", "Couldn't reach the RGB controller", &e,
                   Some(("Try again", Box::new(move || refresh(&u)))));
        }
    }
}

/// Install the one-line udev rule (as root, through Flow's password prompt), then look again.
fn allow_access(ui: &Rc<Ui>) {
    let script = format!(
        "printf '%s\\n' '{}' > {} && udevadm control --reload-rules && \
         udevadm trigger --action=change --subsystem-match=hidraw && udevadm settle --timeout=5",
        UDEV_RULE, UDEV_FILE);
    let args = ["pkexec", "sh", "-c", script.as_str()].map(std::ffi::OsStr::new);
    match gio::Subprocess::newv(&args, gio::SubprocessFlags::NONE) {
        Ok(p) => {
            let u = ui.clone();
            let proc = p.clone();
            p.wait_async(gio::Cancellable::NONE, move |res| {
                let ok = res.is_ok() && proc.is_successful();
                u.st.borrow_mut().asked = ok;
                if !ok {
                    toast(&u, "Access wasn't allowed. You can try again.");
                }
                let u2 = u.clone();
                glib::timeout_add_local_once(Duration::from_millis(800), move || refresh(&u2));
            });
        }
        Err(e) => toast(ui, &format!("Couldn't ask for access: {}", e)),
    }
}

fn show_controls(ui: &Rc<Ui>, mut ctl: Controller) {
    let saved = Settings::load();
    let mut states = BTreeMap::new();
    for z in ctl.zones.clone() {
        let s = ctl.read_state(&z).ok()
            .filter(|s| MODES.iter().any(|m| m.value == s.mode))
            .or_else(|| saved.as_ref().and_then(|v| v.zones.get(&z.index)).map(|s| ZoneState::from(*s)))
            .unwrap_or_default();
        states.insert(z.index, s);
    }
    {
        let mut st = ui.st.borrow_mut();
        st.sync = saved.as_ref().map(|s| s.sync).unwrap_or(true);
        st.states = states;
        st.ctl = Some(ctl);
    }
    build_page(ui);
}

fn build_page(ui: &Rc<Ui>) {
    let page = adw::PreferencesPage::new();
    let (zones, sync, states) = {
        let st = ui.st.borrow();
        (st.ctl.as_ref().map(|c| c.zones.clone()).unwrap_or_default(), st.sync, st.states.clone())
    };
    if zones.is_empty() {
        let u = ui.clone();
        status(ui, "display-brightness-symbolic", "No lighting zones",
               "The controller says none of its RGB headers are in use.",
               Some(("Look again", Box::new(move || refresh(&u)))));
        return;
    }

    let top = adw::PreferencesGroup::builder()
        .title("Lighting")
        .description("Fans and LED strips on your motherboard's RGB headers. Changes show at once \
                      and come back after you sign in.")
        .build();
    let sync_row = adw::SwitchRow::builder()
        .title("Same effect everywhere")
        .subtitle("All headers and the board's own lights match")
        .active(sync)
        .build();
    let u = ui.clone();
    sync_row.connect_active_notify(move |r| {
        let on = r.is_active();
        {
            let mut st = u.st.borrow_mut();
            st.sync = on;
        }
        if on {
            // Everything takes the first zone's look.
            let (first, all): (Option<ZoneState>, Vec<u8>) = {
                let st = u.st.borrow();
                (st.states.values().next().copied(), st.states.keys().copied().collect())
            };
            if let Some(s) = first {
                changed(&u, &all, s);
            }
        } else {
            save(&u);
        }
        let u2 = u.clone();
        glib::idle_add_local_once(move || build_page(&u2));
    });
    top.add(&sync_row);
    page.add(&top);

    if sync {
        let all: Vec<u8> = zones.iter().map(|z| z.index).collect();
        let names: Vec<&str> = zones.iter().map(|z| z.name()).collect();
        let g = adw::PreferencesGroup::builder().title("All zones").description(names.join(" · ")).build();
        add_controls(ui, &g, all, states.values().next().copied().unwrap_or_default());
        page.add(&g);
    } else {
        for z in &zones {
            let desc = if z.leds > 1 { format!("{} LEDs", z.leds) } else { String::new() };
            let g = adw::PreferencesGroup::builder().title(z.name()).description(desc).build();
            add_controls(ui, &g, vec![z.index], states.get(&z.index).copied().unwrap_or_default());
            page.add(&g);
        }
    }
    ui.view.set_content(Some(&page));
}

fn rgba(c: [u8; 3]) -> gdk::RGBA {
    gdk::RGBA::new(c[0] as f32 / 255.0, c[1] as f32 / 255.0, c[2] as f32 / 255.0, 1.0)
}

/// Effect, colour and speed rows for one zone (or all of them).
fn add_controls(ui: &Rc<Ui>, group: &adw::PreferencesGroup, zones: Vec<u8>, initial: ZoneState) {
    let cur = Rc::new(Cell::new(initial));
    let zones = Rc::new(zones);

    let names: Vec<&str> = MODES.iter().map(|m| m.name).collect();
    let effect = adw::ComboRow::builder()
        .title("Effect")
        .model(&gtk::StringList::new(&names))
        .selected(device::mode_index(initial.mode) as u32)
        .build();
    group.add(&effect);

    let colour_row = adw::ActionRow::builder().title("Colour").build();
    let swatches = gtk::Box::builder().spacing(6).valign(gtk::Align::Center).build();
    let picker = gtk::ColorDialogButton::new(Some(gtk::ColorDialog::builder().with_alpha(false).build()));
    picker.set_valign(gtk::Align::Center);
    picker.set_rgba(&rgba(initial.rgb));
    for (i, c) in SWATCHES.iter().enumerate() {
        let b = gtk::Button::builder().css_classes(["swatch", &format!("sw-{}", i)])
            .valign(gtk::Align::Center).tooltip_text(format!("#{:02X}{:02X}{:02X}", c[0], c[1], c[2])).build();
        let p = picker.clone();
        let c = *c;
        b.connect_clicked(move |_| p.set_rgba(&rgba(c)));
        swatches.append(&b);
    }
    colour_row.add_suffix(&swatches);
    colour_row.add_suffix(&picker);
    group.add(&colour_row);

    let speed_row = adw::ActionRow::builder().title("Speed").build();
    let slow = gtk::Label::builder().label("Slow").css_classes(["dim-label", "speed-label"]).build();
    let fast = gtk::Label::builder().label("Fast").css_classes(["dim-label", "speed-label"]).build();
    let scale = gtk::Scale::with_range(gtk::Orientation::Horizontal, 0.0, 100.0, 1.0);
    scale.set_width_request(200);
    scale.set_valign(gtk::Align::Center);
    scale.set_value((255.0 - initial.speed as f64) / 2.55);
    speed_row.add_suffix(&slow);
    speed_row.add_suffix(&scale);
    speed_row.add_suffix(&fast);
    group.add(&speed_row);

    let show_for = {
        let (colour_row, speed_row) = (colour_row.clone(), speed_row.clone());
        move |mode: u8| {
            let m = &MODES[device::mode_index(mode)];
            colour_row.set_visible(m.colour);
            speed_row.set_visible(m.speed);
        }
    };
    show_for(initial.mode);

    {
        let (ui, cur, zones) = (ui.clone(), cur.clone(), zones.clone());
        effect.connect_selected_notify(move |r| {
            let m = &MODES[(r.selected() as usize).min(MODES.len() - 1)];
            show_for(m.value);
            let s = ZoneState { mode: m.value, ..cur.get() };
            cur.set(s);
            changed(&ui, &zones, s);
        });
    }
    {
        let (ui, cur, zones) = (ui.clone(), cur.clone(), zones.clone());
        picker.connect_rgba_notify(move |p| {
            let c = p.rgba();
            let to = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
            let s = ZoneState { rgb: [to(c.red()), to(c.green()), to(c.blue())], ..cur.get() };
            if s != cur.get() {
                cur.set(s);
                changed(&ui, &zones, s);
            }
        });
    }
    {
        let (ui, cur, zones) = (ui.clone(), cur.clone(), zones.clone());
        scale.connect_value_changed(move |sc| {
            let s = ZoneState { speed: (255.0 - sc.value() * 2.55).round().clamp(0.0, 255.0) as u8, ..cur.get() };
            cur.set(s);
            changed(&ui, &zones, s);
        });
    }
}

/// Remember the change and send it to the controller a moment later (sliders move fast).
fn changed(ui: &Rc<Ui>, zones: &[u8], s: ZoneState) {
    let mut st = ui.st.borrow_mut();
    for z in zones {
        st.states.insert(*z, s);
        st.dirty.insert(*z);
    }
    if st.flush.is_none() {
        let u = ui.clone();
        st.flush = Some(glib::timeout_add_local_once(Duration::from_millis(60), move || flush(&u)));
    }
}

fn flush(ui: &Rc<Ui>) {
    let err = {
        let mut st = ui.st.borrow_mut();
        st.flush = None;
        let dirty: Vec<u8> = std::mem::take(&mut st.dirty).into_iter().collect();
        let states = st.states.clone();
        let mut err = None;
        if let Some(ctl) = st.ctl.as_mut() {
            for z in dirty {
                let Some(zone) = ctl.zones.iter().find(|x| x.index == z).cloned() else { continue };
                if let Some(s) = states.get(&z) {
                    if let Err(e) = ctl.set(&zone, s) {
                        err = Some(e.to_string());
                        break;
                    }
                }
            }
        }
        err
    };
    if let Some(e) = err {
        toast(ui, &format!("Couldn't reach the RGB controller: {}", e));
    }
    save(ui);
}

fn save(ui: &Rc<Ui>) {
    let st = ui.st.borrow();
    let settings = Settings {
        sync: st.sync,
        zones: st.states.iter().map(|(k, v)| (*k, Saved::from(*v))).collect(),
    };
    if let Err(e) = settings.save() {
        drop(st);
        toast(ui, &format!("Couldn't save your lighting: {}", e));
    }
}
