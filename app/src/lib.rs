mod adb;
use gordia_core::*;
use slint::ComponentHandle;
use std::{cell::RefCell, path::PathBuf, rc::Rc, sync::{Arc, Mutex}, time::Duration};
slint::include_modules!();

#[derive(Default)]
struct State { addr: String, phys: Option<(u32, u32)> }
type Shared = Arc<Mutex<State>>;

/// Kerja jaringan di thread lain, hasilnya dikirim balik ke UI.
fn job(ui: &App, f: impl FnOnce(&tokio::runtime::Runtime) -> adb::Res<String> + Send + 'static, done: fn(&App)) {
    ui.set_busy(true);
    ui.set_status("Memproses…".into());
    let weak = ui.as_weak();
    std::thread::spawn(move || {
        let r = tokio::runtime::Builder::new_current_thread().enable_all().build().map_err(|e| e.to_string())
            .and_then(|rt| f(&rt));
        let _ = weak.upgrade_in_event_loop(move |ui| {
            ui.set_busy(false);
            match r { Ok(m) => { ui.set_status(m.into()); done(&ui) } Err(e) => ui.set_status(format!("Gagal: {e}").into()) }
        });
    });
}
fn exec(rt: &tokio::runtime::Runtime, dir: &PathBuf, addr: &str, cmds: &[String]) -> adb::Res<Vec<String>> {
    rt.block_on(async {
        tokio::time::timeout(Duration::from_secs(20), adb::run(dir, addr, cmds)).await.map_err(|_| "waktu habis".to_string())?
    })
}
fn load(dir: &PathBuf) -> Snapshot { Snapshot::parse(&std::fs::read_to_string(dir.join("asli.txt")).unwrap_or_default()) }

pub fn start(dir: PathBuf) -> Result<(), slint::PlatformError> {
    let ui = App::new()?;
    let st = Shared::default();
    let timer = Rc::new(RefCell::new(slint::Timer::default()));

    let (w, d) = (ui.as_weak(), dir.clone());
    ui.on_pair(move |addr, code| {
        let (d, addr, code) = (d.clone(), addr.to_string(), code.to_string());
        job(&w.unwrap(), move |rt| {
            rt.block_on(async { tokio::time::timeout(Duration::from_secs(20), adb::pair(&d, &addr, &code)).await.map_err(|_| "waktu habis".to_string())? })?;
            Ok("Pairing berhasil. Sekarang hubungkan.".into())
        }, |_| {});
    });
    let (w, d, s) = (ui.as_weak(), dir.clone(), st.clone());
    ui.on_connect(move |addr| {
        let (d, s, addr) = (d.clone(), s.clone(), addr.to_string());
        job(&w.unwrap(), move |rt| {
            let mut cmds: Vec<String> = ANIM_KEYS.iter().map(|k| format!("settings get global {k}")).collect();
            cmds.push("wm size".into());
            cmds.push("getprop ro.product.model".into());
            let out = exec(rt, &d, &addr, &cmds)?;
            let mut snap = load(&d);
            for (k, v) in ANIM_KEYS.iter().zip(&out) { snap.record(k, v); }
            snap.record_wm(&out[3]);
            std::fs::write(d.join("asli.txt"), snap.dump()).map_err(|e| e.to_string())?;
            let mut s = s.lock().unwrap();
            s.addr = addr;
            s.phys = physical_size(&out[3]);
            Ok(format!("Terhubung: {}. Nilai asli dicatat.", out[4].trim()))
        }, |ui| { ui.set_ready(true); ui.invoke_preview(); });
    });
    let (w, s) = (ui.as_weak(), st.clone());
    ui.on_preview(move || {
        let ui = w.unwrap();
        if let Some(p) = s.lock().unwrap().phys {
            let (a, b) = scaled(p, ui.get_pct().round() as u32);
            ui.set_size_text(format!("{}×{} → {a}×{b}", p.0, p.1).into());
        }
    });
    let (w, d, s) = (ui.as_weak(), dir.clone(), st.clone());
    ui.on_apply_anim(move || {
        let ui = w.unwrap();
        let (d, addr, cmds) = (d.clone(), s.lock().unwrap().addr.clone(), anim_cmds(ui.get_anim()));
        job(&ui, move |rt| { exec(rt, &d, &addr, &cmds)?; Ok("Animasi diterapkan".into()) }, |_| {});
    });
    let (w, d, s, t) = (ui.as_weak(), dir.clone(), st.clone(), timer.clone());
    ui.on_apply_size(move || {
        let ui = w.unwrap();
        let (addr, phys) = { let s = s.lock().unwrap(); (s.addr.clone(), s.phys) };
        let Some(phys) = phys else { return ui.set_status("Resolusi HP tidak terbaca".into()) };
        let back = load(&d).restore().into_iter().find(|c| c.starts_with("wm ")).unwrap_or("wm size reset".into());
        let cmd = resize_cmd(scaled(phys, ui.get_pct().round() as u32), &back);
        let d = d.clone();
        job(&ui, move |rt| { exec(rt, &d, &addr, &[cmd])?; Ok("Balik otomatis kalau tidak dipertahankan".into()) }, |_| {});
        ui.set_countdown(14);
        let w = ui.as_weak();
        t.borrow().start(slint::TimerMode::Repeated, Duration::from_secs(1), move || {
            if let Some(ui) = w.upgrade() { if ui.get_countdown() > 0 { ui.set_countdown(ui.get_countdown() - 1) } }
        });
    });
    let (w, d, s) = (ui.as_weak(), dir.clone(), st.clone());
    ui.on_keep(move || {
        let ui = w.unwrap();
        ui.set_countdown(0);
        let (d, addr) = (d.clone(), s.lock().unwrap().addr.clone());
        job(&ui, move |rt| { exec(rt, &d, &addr, &[KEEP_CMD.into()])?; Ok("Resolusi dipertahankan".into()) }, |_| {});
    });
    let (w, d, s) = (ui.as_weak(), dir, st);
    ui.on_revert(move || {
        let (d, addr) = (d.clone(), s.lock().unwrap().addr.clone());
        job(&w.unwrap(), move |rt| {
            let mut cmds = load(&d).restore();
            cmds.push(KEEP_CMD.into());
            exec(rt, &d, &addr, &cmds)?;
            Ok("Semua kembali ke nilai asli".into())
        }, |ui| ui.set_countdown(0));
    });
    ui.run()
}

#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
fn android_main(app: slint::android::AndroidApp) {
    let dir = app.internal_data_path().expect("folder data");
    slint::android::init(app).expect("init slint");
    start(dir).expect("ui");
}
