mod adb;
mod avatar;
mod engine;
#[cfg(target_os = "android")]
mod android;

use engine::Pending;
use gordia_core::catalog::{Brand, Tweak, ALL, APP_ACTIONS};
use gordia_core::{scaled, DNS};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};
use std::{cell::RefCell, path::PathBuf, rc::Rc, sync::{atomic::{AtomicBool, Ordering}, Mutex}, time::Duration};
slint::include_modules!();

pub(crate) static CAN_BACK: AtomicBool = AtomicBool::new(false);
static UI: Mutex<Option<slint::Weak<App>>> = Mutex::new(None);

/// Jalankan sesuatu di thread UI, kalau UI sedang hidup.
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
fn on_ui(f: impl FnOnce(App) + Send + 'static) {
    let weak = UI.lock().ok().and_then(|u| u.clone());
    if let Some(w) = weak { let _ = w.upgrade_in_event_loop(f); }
}
#[cfg(target_os = "android")]
pub(crate) fn push_stage(stage: i32, message: String) {
    on_ui(move |ui| {
        ui.set_stage(stage);
        ui.set_stage_text(message.into());
    });
}
#[cfg(target_os = "android")]
pub(crate) fn push_connected(message: String) {
    on_ui(move |ui| {
        ui.set_stage(6);
        if ui.get_sheet() == 1 { ui.set_sheet(0); }
        refresh(&ui);
        toast(&ui, &message, true);
    });
}
#[cfg(target_os = "android")]
pub(crate) fn push_back() { on_ui(|ui| ui.invoke_go_back()); }

fn platform(method: &str) -> bool {
    #[cfg(target_os = "android")]
    { android::call(method); true }
    #[cfg(not(target_os = "android"))]
    { let _ = method; false }
}

fn toast(ui: &App, message: &str, ok: bool) {
    ui.set_toast_text(message.into());
    ui.set_toast_ok(ok);
    ui.set_toast_seq(ui.get_toast_seq() + 1);
}

fn model<T: Clone + 'static>(v: Vec<T>) -> ModelRc<T> { ModelRc::new(VecModel::from(v)) }

fn preview(ui: &App) {
    let s = engine::state();
    ui.set_size_text(match s.size {
        Some(p) => { let (a, b) = scaled(p, ui.get_pct().round() as u32); format!("{}×{} → {a}×{b}", p.0, p.1) }
        None => "Connect first".into(),
    }.into());
    ui.set_dpi_text(match s.density {
        Some(d) => format!("{d} → {} dpi", d * ui.get_dpi_pct().round() as u32 / 100),
        None => "Connect first".into(),
    }.into());
}

fn apps(ui: &App) {
    let s = engine::state();
    let snap = engine::snapshot();
    let mut list = s.apps.clone();
    // App yang kita nonaktifkan tidak muncul di daftar "aktif", tapi harus tetap bisa dihidupkan.
    list.extend(snap.0.keys().filter_map(|k| k.strip_prefix("on:disable:")).map(String::from));
    list.sort();
    list.dedup();
    let filter = ui.get_filter().to_ascii_lowercase();
    ui.set_apps(model(list.into_iter().filter(|p| p.to_ascii_lowercase().contains(&filter)).map(SharedString::from).collect()));
}

fn app_items(ui: &App) {
    let pkg = ui.get_selected_app().to_string();
    let Some(dev) = engine::state().device else { return };
    let snap = engine::snapshot();
    ui.set_app_items(model(APP_ACTIONS.iter().map(|a| Item {
        id: a.id.into(), name: a.name.into(), desc: a.desc.into(), extreme: false,
        locked: a.locked(&dev).unwrap_or_default().into(),
        on: snap.on(&a.key(&pkg)) == Some(pkg.as_str()),
    }).collect()));
}

/// Samakan seluruh tampilan dengan keadaan sebenarnya.
fn refresh(ui: &App) {
    let s = engine::state();
    let snap = engine::snapshot();
    ui.set_ready(s.device.is_some());
    ui.set_active_count(snap.active_count() as i32);
    if let Some(d) = &s.device {
        ui.set_model_name(s.model.clone().into());
        let size = s.size.map(|(w, h)| format!("{w}×{h} · ")).unwrap_or_default();
        ui.set_device_spec(format!("{size}{} Hz · API {}", d.max_hz, d.sdk).into());
        ui.set_brand_name(match Brand::detect(&d.manufacturer) {
            Brand::Other => d.manufacturer.clone(),
            b => b.name().into(),
        }.into());
    }
    let item = |t: &Tweak| Item {
        id: t.id.into(), name: t.name.into(), desc: t.desc.into(), extreme: t.extreme,
        locked: match &s.device { Some(d) => t.locked(d).unwrap_or_default(), None => "Connect first".into() }.into(),
        on: snap.on(t.id).is_some(),
    };
    ui.set_tweaks(model(ALL.iter().filter(|t| !t.extreme && t.brand.is_none()).map(item).collect()));
    ui.set_brand_tweaks(model(ALL.iter().filter(|t| t.brand.is_some()).map(item).collect()));
    ui.set_extreme_tweaks(model(ALL.iter().filter(|t| t.extreme).map(item).collect()));
    ui.set_dns(snap.on("dns").and_then(|v| v.parse().ok()).unwrap_or(-1));
    if !ui.get_anim_dirty() {
        if let Some(v) = snap.on("anim").and_then(|v| v.parse().ok()).or(s.anim) { ui.set_anim(v); }
    }
    if ui.get_countdown() == 0 && !ui.get_pct_dirty() {
        ui.set_pct(snap.on("size").and_then(|v| v.parse().ok()).unwrap_or(0.0));
        ui.set_dpi_pct(snap.on("dpi").and_then(|v| v.parse().ok()).unwrap_or(100.0));
    }
    // Tweak Extreme yang masih aktif berarti risikonya sudah disetujui.
    if ALL.iter().any(|t| t.extreme && snap.on(t.id).is_some()) { ui.set_consent(true); }
    preview(ui);
    apps(ui);
    app_items(ui);
}

/// Kerja jaringan di thread lain, hasilnya dikirim balik ke UI.
fn job<T: Send + 'static>(ui: &App, label: &str, f: impl FnOnce() -> Result<T, String> + Send + 'static, done: impl FnOnce(&App, T) + Send + 'static) {
    if ui.get_busy() { return; }
    ui.set_busy_text(format!("{label}…").into());
    ui.set_busy(true);
    let weak = ui.as_weak();
    std::thread::spawn(move || {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).unwrap_or_else(|_| Err("internal error".into()));
        let _ = weak.upgrade_in_event_loop(move |ui| {
            ui.set_busy(false);
            match r {
                Ok(v) => done(&ui, v),
                Err(e) => {
                    toast(&ui, &format!("Failed: {e}"), false);
                    if e.starts_with(adb::LOST) { platform("reconnect"); }
                }
            }
            refresh(&ui);
        });
    });
}
fn say(ui: &App, message: String) { toast(ui, &message, true) }

pub fn start(dir: PathBuf) -> Result<(), slint::PlatformError> {
    engine::init(&dir);
    let ui = App::new()?;
    if let Ok(mut u) = UI.lock() { *u = Some(ui.as_weak()); }
    ui.set_dns_names(model(DNS.iter().map(|d| SharedString::from(d.0)).collect()));
    let timer = Rc::new(slint::Timer::default());
    let pending: Rc<RefCell<Option<Pending>>> = Rc::default();

    let w = ui.as_weak();
    ui.on_pair(move |addr, code| {
        let (addr, code) = (addr.to_string(), code.to_string());
        job(&w.unwrap(), "Pairing", move || engine::pair(&addr, &code), |ui, m| { ui.set_stage(4); ui.set_stage_text(m.clone().into()); say(ui, m) });
    });
    let w = ui.as_weak();
    ui.on_connect(move |addr| {
        let addr = addr.to_string();
        job(&w.unwrap(), "Connecting", move || engine::connect(&addr), |ui, m| { ui.set_stage(6); ui.set_sheet(0); say(ui, m) });
    });
    let w = ui.as_weak();
    ui.on_auto(move |method| {
        let ui = w.unwrap();
        ui.set_stage(1);
        ui.set_stage_text("Preparing…".into());
        if !platform(&method) { toast(&ui, "Only works on Android", false); }
    });
    ui.on_cancel_auto(|| { platform("stopPairing"); });
    let w = ui.as_weak();
    ui.on_toggle(move |id| {
        let id = id.to_string();
        let name = Tweak::find(&id).map_or("tweak", |t| t.name);
        job(&w.unwrap(), &format!("Applying {name}"), move || engine::toggle(&id), say);
    });
    let w = ui.as_weak();
    ui.on_app_toggle(move |id| {
        let ui = w.unwrap();
        let (id, pkg) = (id.to_string(), ui.get_selected_app().to_string());
        if id == "compile" { toast(&ui, "Compiling can take a few minutes", true); }
        let name = APP_ACTIONS.iter().find(|a| a.id == id).map_or("tweak", |a| a.name);
        job(&ui, &format!("Applying {name}"), move || engine::app_toggle(&id, &pkg), say);
    });
    let w = ui.as_weak();
    ui.on_pick_app(move |p| { let ui = w.unwrap(); ui.set_selected_app(p); app_items(&ui); });
    let w = ui.as_weak();
    ui.on_filter_apps(move || apps(&w.unwrap()));
    let w = ui.as_weak();
    ui.on_preview(move || preview(&w.unwrap()));
    let w = ui.as_weak();
    ui.on_set_dns(move |i| job(&w.unwrap(), "Applying DNS", move || engine::set_dns(i), say));

    // Hitung mundur 15 detik untuk ukuran layar dan DPI.
    // `anim` dan `screen` (true = DPI) dijalankan berurutan dalam satu pekerjaan.
    let (w, t, p) = (ui.as_weak(), timer.clone(), pending.clone());
    let apply: Rc<dyn Fn(Option<f32>, Option<(bool, u32)>)> = Rc::new(move |anim, screen| {
        let ui = w.unwrap();
        if ui.get_countdown() > 0 { return toast(&ui, "Keep the change or wait first", false); }
        if ui.get_busy() { return; }
        let (w, t, p) = (ui.as_weak(), t.clone(), p.clone());
        // Timer dan Pending hanya hidup di thread UI, jadi hasil dijemput lewat timer pendek.
        let slot = std::sync::Arc::new(Mutex::new(None::<Pending>));
        let out = slot.clone();
        job(&ui, if screen.is_some() { "Applying display changes" } else { "Applying animation scale" }, move || {
            let mut done = Vec::new();
            if let Some(v) = anim { done.push(engine::set_anim(v)?); }
            match screen {
                // Nilai asli (0% turun / 100% DPI) cukup dikembalikan, tanpa hitung mundur.
                Some((false, 0)) => done.push(engine::reset_screen("size")?),
                Some((true, 100)) => done.push(engine::reset_screen("dpi")?),
                Some((is_dpi, pct)) => {
                    let r = if is_dpi { engine::set_density(pct) } else { engine::set_size(pct) }?;
                    if let Ok(mut s) = out.lock() { *s = Some(r); }
                }
                None => {}
            }
            Ok(done.join(" · "))
        }, move |ui, m| {
            if anim.is_some() { ui.set_anim_dirty(false); }
            if matches!(screen, Some((false, _))) { ui.set_pct_dirty(false); }
            if matches!(screen, Some((false, 1..))) || matches!(screen, Some((true, v)) if v != 100) { ui.set_countdown(14); }
            if !m.is_empty() { say(ui, m); }
        });
        let poll = t.clone();
        poll.start(slint::TimerMode::Repeated, Duration::from_secs(1), move || {
            let Some(ui) = w.upgrade() else { return };
            if let Some(v) = slot.lock().ok().and_then(|mut s| s.take()) { *p.borrow_mut() = Some(v); }
            if ui.get_countdown() > 1 {
                ui.set_countdown(ui.get_countdown() - 1);
            } else if ui.get_countdown() == 1 {
                ui.set_countdown(0);
                t.stop();
                if let Some(v) = p.borrow_mut().take() {
                    let weak = ui.as_weak();
                    std::thread::spawn(move || {
                        engine::expired(&v);
                        let _ = weak.upgrade_in_event_loop(|ui| { refresh(&ui); toast(&ui, "Screen restored automatically", true); });
                    });
                }
            } else if !ui.get_busy() {
                t.stop();
            }
        });
    });
    let (w, run) = (ui.as_weak(), apply.clone());
    ui.on_apply_home(move || {
        let ui = w.unwrap();
        let anim = ui.get_anim_dirty().then(|| (ui.get_anim() * 10.0).round() / 10.0);
        let size = ui.get_pct_dirty().then(|| (false, ui.get_pct().round() as u32));
        if anim.is_none() && size.is_none() { return toast(&ui, "Tap a card above to pick a value first", false); }
        run(anim, size);
    });
    let w = ui.as_weak();
    ui.on_apply_screen(move |is_dpi| {
        let ui = w.unwrap();
        let pct = if is_dpi { ui.get_dpi_pct() } else { ui.get_pct() }.round() as u32;
        apply(None, Some((is_dpi, pct)));
    });
    let w = ui.as_weak();
    ui.on_keep(move || {
        // Hitungan berhenti hanya setelah HP benar-benar menerima perintah.
        job(&w.unwrap(), "Keeping changes", engine::keep, |ui, m| { ui.set_countdown(0); say(ui, m) });
    });
    let (w, t, p) = (ui.as_weak(), timer, pending);
    ui.on_revert(move || {
        let ui = w.unwrap();
        if ui.get_busy() { return; }
        t.stop();
        p.borrow_mut().take();
        ui.set_countdown(0);
        job(&ui, "Restoring", engine::revert_all, |ui, m| { ui.set_consent(false); say(ui, m) });
    });
    ui.on_back_state(|v| CAN_BACK.store(v, Ordering::Relaxed));
    refresh(&ui);
    let _frames = avatar::attach(&ui);
    ui.run()
}
