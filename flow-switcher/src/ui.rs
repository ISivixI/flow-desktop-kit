//! The OS Switcher window (GTK 4 + libadwaita), in the style of the other Flow Desktop Kit apps.

use crate::{marks, Pc};
use adw::prelude::*;
use flow_switcher::sleep::Ready;
use flow_switcher::systems::System;
use flow_switcher::HELPER;
use gtk::{gdk, gio, glib};
use std::cell::{Cell, RefCell};
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::rc::Rc;
use std::time::Duration;

const APP_ID: &str = "org.flowos.Switcher";

const CSS: &str = "
.here-pill { font-size: 9.5pt; font-weight: 600; padding: 3px 11px; border-radius: 99px;
             background: alpha(@success_color, 0.16); color: @success_color; }
row.system { padding-top: 6px; padding-bottom: 6px; }
row.system button { padding-left: 15px; padding-right: 15px; }
.setup-card { padding: 16px; border-radius: 12px; background: alpha(@accent_bg_color, 0.22); }
window.going { background: #17171a; color: #ffffff; }
.going-title { font-size: 22pt; font-weight: 700; }
.going-line { font-size: 12pt; color: alpha(#ffffff, 0.75); }
.going-dot { min-width: 9px; min-height: 9px; border-radius: 99px; background: alpha(#ffffff, 0.32); }
.going-dot.on { background: #ffffff; }
.going-from { opacity: 0.45; }
window.going button { background: alpha(#ffffff, 0.14); color: #ffffff; }
window.going button:hover { background: alpha(#ffffff, 0.22); }
";

/// Time to press Cancel before the PC starts saving.
const GRACE: Duration = Duration::from_millis(1500);

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Start {
    Window,
    Switch(u16),
    Ask(u16),
}

struct Ui {
    win: adw::ApplicationWindow,
    view: adw::ToolbarView,
    toasts: adw::ToastOverlay,
    /// A switch is under way: the buttons do nothing until it ends.
    going: Cell<bool>,
    here: RefCell<(String, String)>,
    others: RefCell<Vec<System>>,
}

pub fn run(start: Start) -> ExitCode {
    let app = adw::Application::builder().application_id(APP_ID)
        .flags(gio::ApplicationFlags::HANDLES_COMMAND_LINE).build();
    let ui: Rc<RefCell<Option<Rc<Ui>>>> = Rc::default();
    app.connect_startup(|_| {
        let css = gtk::CssProvider::new();
        css.load_from_string(CSS);
        gtk::style_context_add_provider_for_display(
            &gdk::Display::default().expect("a display"), &css, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION);
    });
    // The top bar may start this while the window is already open, so what to do travels along.
    app.connect_command_line(move |app, cl| {
        let args: Vec<String> = cl.arguments().iter().map(|a| a.to_string_lossy().into_owned()).collect();
        let id = args.get(2).and_then(|a| u16::from_str_radix(a, 16).ok());
        let start = match (args.get(1).map(String::as_str), id) {
            (Some("--switch"), Some(id)) => Start::Switch(id),
            (Some("--ask"), Some(id)) => Start::Ask(id),
            _ => Start::Window,
        };
        let open = ui.borrow().clone().filter(|u| u.win.application().is_some());
        let u = open.unwrap_or_else(|| {
            let u = window(app);
            *ui.borrow_mut() = Some(u.clone());
            u
        });
        if !u.going.get() {
            refresh(&u);
            begin(&u, start);
            if start == Start::Window {
                look_for_gone(&u);
            }
        }
        glib::ExitCode::SUCCESS
    });
    let mut args = vec!["flow-switcher".to_string()];
    match start {
        Start::Window => {}
        Start::Switch(id) => args.extend(["--switch".into(), format!("{id:04X}")]),
        Start::Ask(id) => args.extend(["--ask".into(), format!("{id:04X}")]),
    }
    ExitCode::from(app.run_with_args(&args).get() as u8)
}

fn window(app: &adw::Application) -> Rc<Ui> {
    let win = adw::ApplicationWindow::builder()
        .application(app).title("OS Switcher").default_width(620).default_height(640).build();
    let view = adw::ToolbarView::new();
    view.add_top_bar(&adw::HeaderBar::new());
    let toasts = adw::ToastOverlay::new();
    toasts.set_child(Some(&view));
    win.set_content(Some(&toasts));
    snapshot(&win);
    Rc::new(Ui { win, view, toasts, going: Cell::new(false), here: RefCell::default(), others: RefCell::default() })
}

/// Do what the top bar asked for, or just show the window.
fn begin(ui: &Rc<Ui>, start: Start) {
    let find = |id| ui.others.borrow().iter().find(|s| s.id == id).cloned();
    match start {
        Start::Switch(id) if allowed() => match find(id) {
            Some(s) => return going(ui, s, true), // straight away, without the window
            None => toast(ui, "That system isn't on this PC any more."),
        },
        Start::Ask(id) if allowed() => {
            ui.win.present();
            match find(id) {
                Some(s) => ask(ui, s),
                None => toast(ui, "That system isn't on this PC any more."),
            }
            return;
        }
        _ => {}
    }
    ui.win.present();
}

/// Testing aid: FLOW_SWITCHER_SNAPSHOT=FILE saves a picture of a window, then quits.
fn snapshot(win: &impl IsA<gtk::Window>) {
    let Ok(path) = std::env::var("FLOW_SWITCHER_SNAPSHOT") else { return };
    let w = win.clone().upcast::<gtk::Window>();
    glib::timeout_add_local_once(Duration::from_millis(1200), move || {
        if !w.is_visible() {
            return;
        }
        let paintable = gtk::WidgetPaintable::new(Some(&w));
        let snap = gtk::Snapshot::new();
        paintable.snapshot(&snap, w.width() as f64, w.height() as f64);
        if let (Some(node), Some(r)) = (snap.to_node(), w.native().and_then(|n| n.renderer())) {
            let _ = r.render_texture(&node, None).save_to_png(&path);
        }
        std::process::exit(0);
    });
}

fn toast(ui: &Ui, text: &str) {
    ui.toasts.add_toast(adw::Toast::builder().title(glib::markup_escape_text(text)).timeout(8).build());
}

fn mark(kind: &str, name: &str, size: i32) -> gtk::Image {
    let svg = marks::svg(kind, name, size as u32 * 2); // drawn at twice the size, for sharp screens
    let img = gtk::Image::builder().pixel_size(size).build();
    if let Ok(t) = gdk::Texture::from_bytes(&glib::Bytes::from(svg.as_bytes())) {
        img.set_paintable(Some(&t));
    }
    img
}

// ------------------------------------------------------------------- pages

/// The helper as it was built with this app.
fn own_helper() -> PathBuf {
    let next_to = std::env::current_exe().ok().and_then(|p| Some(p.parent()?.join("flow-switcher-helper")));
    match next_to {
        Some(p) if p.exists() => p,
        _ => PathBuf::from(std::env::var_os("HOME").unwrap_or_default())
            .join(".local/share/flow-switcher/flow-switcher-helper"),
    }
}

/// "Allow" was pressed, and the helper isn't from an older version.
fn allowed() -> bool {
    if cfg!(debug_assertions) && std::env::var_os("FLOW_SWITCHER_DEMO").is_some() {
        return std::env::var("FLOW_SWITCHER_DEMO").as_deref() != Ok("allow");
    }
    match (std::fs::read(HELPER), std::fs::read(own_helper())) {
        (Ok(a), Ok(b)) => a == b,
        (Ok(_), Err(_)) => true,
        _ => false,
    }
}

fn status(ui: &Rc<Ui>, icon: &str, title: &str, text: &str, button: Option<(&str, bool, Box<dyn Fn()>)>) {
    let page = adw::StatusPage::builder().icon_name(icon).title(title).description(text).build();
    if let Some((label, main, action)) = button {
        let b = gtk::Button::builder().label(label).halign(gtk::Align::Center).css_classes(["pill"]).build();
        if main {
            b.add_css_class("suggested-action");
        }
        b.connect_clicked(move |_| action());
        page.set_child(Some(&b));
    }
    ui.view.set_content(Some(&page));
}

/// Look at the PC again, and show the page that fits.
fn refresh(ui: &Rc<Ui>) {
    let pc = Pc::look();
    *ui.here.borrow_mut() = pc.here.clone();
    *ui.others.borrow_mut() = pc.others.clone();
    let u = ui.clone();
    if !pc.uefi {
        return status(ui, "computer-symbolic", "This PC starts the older way",
                      "OS Switcher needs UEFI, and this system was started in legacy BIOS mode.", None);
    }
    if pc.others.is_empty() {
        return status(ui, "computer-symbolic", "No other systems found",
                      "Install another system on this PC and it shows up here.",
                      Some(("Look again", false, Box::new(move || refresh(&u)))));
    }
    if !allowed() {
        return status(ui, "changes-allow-symbolic", "Let OS Switcher choose what starts next",
                      "Going to another system changes one setting on your motherboard, for the next start \
                       only. You enter your password once.",
                      Some(("Allow", true, Box::new(move || allow(&u)))));
    }
    list(ui, &pc);
}

fn system_row(kind: &str, name: &str, disk: &str) -> adw::ActionRow {
    let row = adw::ActionRow::builder().title(glib::markup_escape_text(name))
        .subtitle(glib::markup_escape_text(disk)).css_classes(["system"]).build();
    row.add_prefix(&mark(kind, name, 40));
    row
}

fn list(ui: &Rc<Ui>, pc: &Pc) {
    let page = adw::PreferencesPage::new();

    let g = adw::PreferencesGroup::builder().title("This PC").build();
    let row = system_row(&pc.here.0, &pc.here.1, &pc.disk);
    row.add_suffix(&gtk::Label::builder().label("Running now").css_classes(["here-pill"])
        .valign(gtk::Align::Center).build());
    g.add(&row);
    page.add(&g);

    if let Ready::SetUp { gib } = pc.ready {
        page.add(&setup_card(ui, &pc.here.1, gib));
    }

    let about = match &pc.ready {
        Ready::Yes => "Switch keeps your open apps for when you return. Restart closes them.".to_string(),
        Ready::SetUp { .. } => String::new(),
        Ready::No(why) => format!("{why} You can still restart."),
    };
    let g = adw::PreferencesGroup::builder().title("Other systems")
        .description(glib::markup_escape_text(&about)).build();
    for s in &pc.others {
        let row = system_row(&s.kind, &s.name, &s.disk);
        let restart = gtk::Button::builder().label("Restart").valign(gtk::Align::Center)
            .tooltip_text(format!("Close your apps and restart into {}", s.name)).build();
        let (u, sys) = (ui.clone(), s.clone());
        restart.connect_clicked(move |_| ask(&u, sys.clone()));
        row.add_suffix(&restart);
        if pc.ready == Ready::Yes {
            let switch = gtk::Button::builder().label("Switch").valign(gtk::Align::Center)
                .css_classes(["suggested-action"])
                .tooltip_text(format!("Save your open apps and go to {}", s.name)).build();
            let (u, sys) = (ui.clone(), s.clone());
            switch.connect_clicked(move |_| going(&u, sys.clone(), true));
            row.add_suffix(&switch);
        }
        g.add(&row);
    }
    page.add(&g);

    if home(".local/bin/flow-dock").exists() || cfg!(debug_assertions) {
        let g = adw::PreferencesGroup::new();
        let bar = adw::SwitchRow::builder().title("Show in the top bar")
            .subtitle("Switch from any app, next to performance mode").active(in_top_bar()).build();
        let u = ui.clone();
        bar.connect_active_notify(move |r| if let Err(e) = set_top_bar(r.is_active()) {
            toast(&u, &format!("Couldn't save that: {e}"));
        });
        g.add(&bar);
        page.add(&g);
    }
    ui.view.set_content(Some(&page));
}

fn setup_card(ui: &Rc<Ui>, here: &str, gib: u64) -> adw::PreferencesGroup {
    let text = if gib > 0 {
        format!("{here} needs {gib} GB on this disk to save your open apps. Until then you can still restart.")
    } else {
        format!("{here} needs a change to its startup files to bring your open apps back. Until then you can still restart.")
    };
    let card = gtk::Box::builder().spacing(14).css_classes(["setup-card"]).build();
    let words = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(5).hexpand(true).build();
    words.append(&gtk::Label::builder().label("Set up Switch").xalign(0.0).css_classes(["heading"]).build());
    words.append(&gtk::Label::builder().label(text).xalign(0.0).wrap(true).build());
    let b = gtk::Button::builder().label("Set up").valign(gtk::Align::Center).css_classes(["suggested-action"]).build();
    let u = ui.clone();
    b.connect_clicked(move |b| confirm_setup(&u, b, gib));
    card.append(&words);
    card.append(&b);
    let g = adw::PreferencesGroup::new();
    g.add(&card);
    g
}

// ----------------------------------------------------------------- settings

fn home(rest: &str) -> PathBuf {
    Path::new(&std::env::var_os("HOME").unwrap_or_default()).join(rest)
}

/// The dock and top bar's own settings file.
fn dock_config() -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).unwrap_or_else(|| home(".config")).join("flow-dock/config.json")
}

fn read_dock_config() -> Option<serde_json::Map<String, serde_json::Value>> {
    match std::fs::read(dock_config()) {
        Ok(b) => serde_json::from_slice(&b).ok(),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Some(Default::default()),
        Err(_) => None,
    }
}

fn in_top_bar() -> bool {
    read_dock_config().and_then(|c| c.get("show_switcher")?.as_bool()).unwrap_or(true)
}

fn set_top_bar(on: bool) -> Result<(), String> {
    // A file that can't be read is left alone: writing would lose the dock's other settings.
    let mut cfg = read_dock_config().ok_or("the dock's settings can't be read")?;
    cfg.insert("show_switcher".into(), on.into());
    let path = dock_config();
    let write = || {
        std::fs::create_dir_all(path.parent().unwrap())?;
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_string_pretty(&cfg)?)?;
        std::fs::rename(&tmp, &path)
    };
    write().map_err(|e: std::io::Error| e.to_string())
}

// ----------------------------------------------------------------- actions

/// Runs the root helper, and gives back what went wrong, if anything. `Err("")` means the
/// password prompt was closed.
fn helper(program: &Path, args: &[&str], done: impl FnOnce(Result<(), String>) + 'static) {
    let mut argv: Vec<&OsStr> = vec![OsStr::new("pkexec"), program.as_os_str()];
    argv.extend(args.iter().map(OsStr::new));
    match gio::Subprocess::newv(&argv, gio::SubprocessFlags::STDERR_PIPE) {
        Ok(p) => {
            let proc = p.clone();
            p.communicate_utf8_async(None, gio::Cancellable::NONE, move |res| {
                done(match (res, proc.has_exited().then(|| proc.exit_status())) {
                    (Ok(_), Some(0)) => Ok(()),
                    (Ok(_), Some(126 | 127)) => Err(String::new()),
                    (Ok((_, err)), _) => Err(err.map(|e| e.trim().to_string()).filter(|e| !e.is_empty())
                        .unwrap_or_else(|| "Something went wrong.".into())),
                    (Err(e), _) => Err(e.to_string()),
                });
            });
        }
        Err(e) => done(Err(format!("Couldn't ask for permission: {e}"))),
    }
}

/// Hides systems that were deleted but are still in the firmware's list.
fn look_for_gone(ui: &Rc<Ui>) {
    if !Path::new(HELPER).exists() || !allowed() {
        return;
    }
    let Ok(p) = gio::Subprocess::newv(&["pkexec", HELPER, "gone"].map(OsStr::new), gio::SubprocessFlags::STDOUT_PIPE)
        else { return };
    let (u, proc) = (ui.clone(), p.clone());
    p.communicate_utf8_async(None, gio::Cancellable::NONE, move |r| {
        let Ok((Some(found), _)) = r else { return };
        let file = crate::gone_file();
        if !proc.is_successful() || std::fs::read_to_string(&file).unwrap_or_default() == found.as_str() {
            return;
        }
        let _ = std::fs::create_dir_all(file.parent().unwrap());
        if std::fs::write(&file, found.as_str()).is_ok() && !u.going.get() {
            refresh(&u);
        }
    });
}

fn allow(ui: &Rc<Ui>) {
    let u = ui.clone();
    helper(&own_helper(), &["allow"], move |r| {
        refresh(&u);
        look_for_gone(&u);
        if let Err(e) = r {
            toast(&u, if e.is_empty() { "Access wasn't allowed. You can try again." } else { &e });
        }
    });
}

fn confirm_setup(ui: &Rc<Ui>, button: &gtk::Button, gib: u64) {
    let text = if gib > 0 {
        format!("This sets aside {gib} GB on this disk and updates the files that start this system. It can take a few minutes.")
    } else {
        "This updates the files that start this system. It can take a few minutes.".into()
    };
    let d = adw::AlertDialog::new(Some("Set up Switch?"), Some(&text));
    d.add_responses(&[("cancel", "Cancel"), ("go", "Set up")]);
    d.set_response_appearance("go", adw::ResponseAppearance::Suggested);
    d.set_close_response("cancel");
    let (u, b) = (ui.clone(), button.clone());
    d.connect_response(Some("go"), move |_, _| {
        b.set_sensitive(false);
        b.set_label("Setting up…");
        let (u, b) = (u.clone(), b.clone());
        helper(Path::new(HELPER), &["setup"], move |r| {
            b.set_label("Set up");
            b.set_sensitive(true);
            refresh(&u);
            match r {
                Ok(()) => toast(&u, "Switch is ready."),
                Err(e) if e.is_empty() => toast(&u, "Nothing was changed."),
                Err(e) => toast(&u, &e),
            }
        });
    });
    d.present(Some(&ui.win));
}

fn ask(ui: &Rc<Ui>, s: System) {
    if ui.going.get() {
        return;
    }
    let d = adw::AlertDialog::new(Some(&format!("Restart into {}?", s.name)),
                                  Some("Your open apps will close. Save your work first."));
    d.add_responses(&[("cancel", "Cancel"), ("go", "Restart")]);
    d.set_response_appearance("go", adw::ResponseAppearance::Suggested);
    d.set_default_response(Some("go"));
    d.set_close_response("cancel");
    let u = ui.clone();
    d.connect_response(Some("go"), move |_, _| going(&u, s.clone(), false));
    d.present(Some(&ui.win));
}

/// The full screen shown from the click until the PC restarts. After a switch, this same
/// program is still running when you come back, so it closes the screen then.
fn going(ui: &Rc<Ui>, s: System, keep: bool) {
    if ui.going.replace(true) {
        return;
    }
    let here = ui.here.borrow().clone();
    let col = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(12)
        .halign(gtk::Align::Center).valign(gtk::Align::Center).build();
    let pair = gtk::Box::builder().spacing(26).halign(gtk::Align::Center).margin_bottom(18).build();
    let from = mark(&here.0, &here.1, 84);
    from.add_css_class("going-from");
    pair.append(&from);
    let dots = gtk::Box::builder().spacing(9).valign(gtk::Align::Center).build();
    let dot: Vec<gtk::Box> = (0..3).map(|_| gtk::Box::builder().css_classes(["going-dot"])
        .valign(gtk::Align::Center).build()).collect();
    dot.iter().for_each(|d| dots.append(d));
    dot[0].add_css_class("on");
    pair.append(&dots);
    pair.append(&mark(&s.kind, &s.name, 84));
    col.append(&pair);
    col.append(&gtk::Label::builder().label(format!("Going to {}", s.name)).css_classes(["going-title"]).build());
    let line = gtk::Label::builder().label(if keep { "Saving your open apps…" } else { "Closing your apps…" })
        .css_classes(["going-line"]).build();
    col.append(&line);
    let cancel = gtk::Button::builder().label("Cancel").halign(gtk::Align::Center).margin_top(18)
        .css_classes(["pill"]).build();
    col.append(&cancel);

    let full = gtk::Window::builder().application(&ui.win.application().expect("an app"))
        .title("OS Switcher").decorated(false).css_classes(["going"]).child(&col).build();
    full.fullscreen();
    snapshot(&full);
    full.present();

    let step = Cell::new(0);
    let (weak, tick) = (full.downgrade(), Duration::from_millis(400));
    glib::timeout_add_local(tick, move || {
        if weak.upgrade().is_none_or(|w| !w.is_visible()) {
            return glib::ControlFlow::Break;
        }
        dot[step.get()].remove_css_class("on");
        step.set((step.get() + 1) % 3);
        dot[step.get()].add_css_class("on");
        glib::ControlFlow::Continue
    });

    let u = ui.clone();
    let wait: Rc<RefCell<Option<glib::SourceId>>> = Rc::default();
    let (w2, f2, c2) = (wait.clone(), full.clone(), cancel.clone());
    *wait.borrow_mut() = Some(glib::timeout_add_local_once(GRACE, move || {
        w2.borrow_mut().take();
        c2.set_visible(false); // past the point where it can be stopped safely
        let id = format!("{:04X}", s.id);
        helper(Path::new(HELPER), &[if keep { "switch" } else { "restart" }, &id, &s.name], move |r| {
            if r.is_ok() && !keep {
                return; // the PC is restarting: leave the screen up
            }
            end(&u, &f2);
            match r {
                Ok(()) if !u.win.is_visible() => u.win.destroy(),
                Ok(()) => refresh(&u),
                Err(e) => {
                    refresh(&u);
                    u.win.present();
                    toast(&u, if e.is_empty() { "OS Switcher isn't allowed to do that." } else { &e });
                }
            }
        });
    }));
    let (u, f) = (ui.clone(), full.clone());
    cancel.connect_clicked(move |_| {
        if let Some(id) = wait.borrow_mut().take() {
            id.remove();
            end(&u, &f);
            if !u.win.is_visible() {
                u.win.destroy();
            }
        }
    });
}

fn end(ui: &Ui, full: &gtk::Window) {
    ui.going.set(false);
    full.destroy();
}
