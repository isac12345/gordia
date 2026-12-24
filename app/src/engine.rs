//! Operasi ke HP. Semua fungsi memblokir, jadi dipanggil dari thread kerja.
use crate::adb::{self, Res};
use gordia_core::catalog::{AppAction, Device, Tweak};
use gordia_core::*;
use std::{path::{Path, PathBuf}, sync::{Mutex, MutexGuard, OnceLock}, time::{Duration, SystemTime, UNIX_EPOCH}};

#[derive(Default, Clone)]
pub struct State {
    pub addr: String,
    pub model: String,
    pub device: Option<Device>,
    pub size: Option<(u32, u32)>,
    pub density: Option<u32>,
    pub apps: Vec<String>,
    /// Skala animasi HP saat tersambung.
    pub anim: Option<f32>,
}

static DIR: OnceLock<PathBuf> = OnceLock::new();
static STATE: Mutex<Option<State>> = Mutex::new(None);
/// Satu operasi ADB pada satu waktu.
static BUSY: Mutex<()> = Mutex::new(());

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> { m.lock().unwrap_or_else(|e| e.into_inner()) }
pub fn init(dir: &Path) { let _ = DIR.set(dir.to_path_buf()); }
fn dir() -> Res<&'static PathBuf> { DIR.get().ok_or_else(|| "data folder is not ready".into()) }
pub fn state() -> State { lock(&STATE).clone().unwrap_or_default() }

pub fn snapshot() -> Snapshot {
    DIR.get().and_then(|d| std::fs::read_to_string(d.join("asli.txt")).ok()).map(|s| Snapshot::parse(&s)).unwrap_or_default()
}
fn save(s: &Snapshot) -> Res<()> {
    let d = dir()?;
    let tmp = d.join("asli.tmp");
    std::fs::write(&tmp, s.dump()).and_then(|_| std::fs::rename(&tmp, d.join("asli.txt"))).map_err(|e| e.to_string())
}

fn block<T>(secs: u64, f: impl std::future::Future<Output = Res<T>>) -> Res<T> {
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().map_err(|e| e.to_string())?;
    rt.block_on(async { tokio::time::timeout(Duration::from_secs(secs), f).await.map_err(|_| "timed out".to_string())? })
}
fn exec_at(addr: &str, cmds: &[String], secs: u64) -> Res<Vec<String>> {
    if cmds.is_empty() { return Ok(Vec::new()); }
    let r = adb::run(dir()?, addr, cmds, secs);
    // Jangan biarkan layar tetap bilang "Connected" kalau sambungannya sudah putus.
    if r.as_ref().is_err_and(|e| e.starts_with(adb::LOST)) { *lock(&STATE) = None; }
    r
}
pub fn connected() -> bool { state().device.is_some() }
/// Alamat terakhir yang berhasil, untuk menyambung otomatis.
pub fn saved_addr() -> Option<String> {
    let s = std::fs::read_to_string(DIR.get()?.join("link.txt")).ok()?;
    Some(s.trim().to_string()).filter(|s| !s.is_empty())
}
fn addr() -> Res<String> {
    let a = state().addr;
    if a.is_empty() { Err("not connected".into()) } else { Ok(a) }
}
fn device() -> Res<Device> { state().device.ok_or_else(|| "not connected".into()) }

pub fn pair(addr: &str, code: &str) -> Res<String> {
    let _g = lock(&BUSY);
    block(20, adb::pair(dir()?, addr, code))?;
    Ok("Paired. Now connect.".into())
}

pub fn connect(addr: &str) -> Res<String> {
    let _g = lock(&BUSY);
    let cmds: Vec<String> = [
        "getprop ro.product.model",
        "getprop ro.product.manufacturer",
        "getprop ro.build.version.sdk",
        "wm size",
        "wm density",
        "dumpsys display | grep -oE 'fps=[0-9]+(\\.[0-9]+)?' || true",
        "pm list packages -e",
        "echo \"$(getprop ro.gfx.driver.0)$(getprop ro.gfx.driver.1)\"",
        "pm list packages -e -3",
        "settings get global animator_duration_scale",
    ].iter().map(|s| s.to_string()).collect();
    let out = exec_at(addr, &cmds, 30)?;
    let packages = |s: &str| s.lines().filter_map(|l| l.trim().strip_prefix("package:")).map(String::from).collect::<Vec<_>>();
    let max_hz = out[5].lines().filter_map(|l| l.trim().strip_prefix("fps=")?.parse::<f32>().ok()).fold(60.0, f32::max).round() as u32;
    let mut apps = packages(&out[8]);
    apps.sort();
    let dev = Device {
        manufacturer: out[1].trim().into(),
        sdk: out[2].trim().parse().unwrap_or(30),
        max_hz,
        enabled: packages(&out[6]),
        gpu_driver: !out[7].trim().is_empty(),
    };
    let model = out[0].trim().to_string();
    *lock(&STATE) = Some(State {
        addr: addr.into(), model: model.clone(), device: Some(dev),
        size: physical_size(&out[3]), density: physical_density(&out[4]), apps,
        anim: Some(out[9].trim().parse().unwrap_or(1.0)),
    });
    if let Some(d) = DIR.get() { let _ = std::fs::write(d.join("link.txt"), addr); }
    Ok(format!("Connected: {model}"))
}

/// Catat nilai asli lalu terapkan. Catatan disimpan SEBELUM HP diubah.
fn apply(c: Change, on_value: &str) -> Res<()> {
    let a = addr()?;
    let secs = if c.key.starts_with("compile:") { 600 } else { 20 };
    let values = exec_at(&a, &c.read, 20)?;
    let mut snap = snapshot();
    let fresh = snap.undo(&c.key).is_none();
    snap.remember(&c.key, &c.undo_cmd(&values));
    save(&snap)?;
    if let Err(e) = exec_at(&a, &c.apply, secs) {
        // Gagal di tengah jalan: kembalikan yang sempat berubah, jangan tinggalkan setengah jadi.
        if fresh { let _ = turn_off(&c.key); }
        return Err(explain(&c.key, e));
    }
    let mut snap = snapshot();
    snap.set_on(&c.key, on_value);
    save(&snap)
}
fn explain(key: &str, error: String) -> String {
    if error.starts_with(adb::LOST) { return error; }
    if key.starts_with("gamemode:") || key.starts_with("gscale:") { return "this app is not a game that supports Game Mode".into(); }
    if key == "fixed" { return "this phone does not support Fixed performance".into(); }
    error
}
fn undo_line(undo: &str) -> String { format!("{{ {undo}; }} || echo GAGAL") }
fn turn_off(key: &str) -> Res<()> {
    let mut snap = snapshot();
    if let Some(u) = snap.undo(key).map(String::from) {
        let out = exec_at(&addr()?, &[undo_line(&u)], 60)?;
        if out.iter().any(|o| o.contains("GAGAL")) { return Err("the phone refused to restore the old value".into()); }
    }
    snap.forget(key);
    save(&snap)
}

pub fn toggle(id: &str) -> Res<String> {
    let _g = lock(&BUSY);
    let t = Tweak::find(id).ok_or("unknown tweak")?;
    if snapshot().on(t.id).is_some() {
        turn_off(t.id)?;
        return Ok(format!("{} turned off", t.name));
    }
    let d = device()?;
    if let Some(why) = t.locked(&d) { return Err(why); }
    apply(t.change(&d), "1")?;
    Ok(format!("{} turned on", t.name))
}

pub fn app_toggle(action: &str, pkg: &str) -> Res<String> {
    let _g = lock(&BUSY);
    let a = AppAction::find(action).ok_or("unknown action")?;
    let key = a.key(pkg);
    if snapshot().on(&key) == Some(pkg) {
        turn_off(&key)?;
        return Ok(format!("{} turned off", a.name));
    }
    if let Some(why) = a.locked(&device()?) { return Err(why); }
    apply(a.change(pkg).ok_or("invalid package name")?, pkg)?;
    Ok(format!("{} applied", a.name))
}

pub fn set_anim(scale: f32) -> Res<String> {
    let _g = lock(&BUSY);
    apply(anim_change(scale), &format!("{scale:.1}"))?;
    Ok(format!("Animation scale {scale:.1}×"))
}
pub fn set_dns(index: i32) -> Res<String> {
    let _g = lock(&BUSY);
    let Ok(i) = usize::try_from(index) else {
        turn_off("dns")?;
        return Ok("DNS restored".into());
    };
    apply(dns_change(i).ok_or("unknown DNS")?, &i.to_string())?;
    Ok(format!("Private DNS: {}", DNS[i].0))
}

/// Ubah layar dengan pengaman 15 detik. Mengembalikan nilai `on` sebelumnya.
fn guarded_apply(c: Change, on_value: &str) -> Res<Option<String>> {
    let a = addr()?;
    let values = exec_at(&a, &c.read, 20)?;
    let back = c.undo_cmd(&values);
    let mut snap = snapshot();
    let before = snap.on(&c.key).map(String::from);
    snap.remember(&c.key, &back);
    save(&snap)?;
    let token = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(1);
    exec_at(&a, &[guarded(&c.apply.join(" && "), &back, token)], 20)?;
    snap.set_on(&c.key, on_value);
    save(&snap)?;
    Ok(before)
}
pub struct Pending { pub key: &'static str, pub before: Option<String> }

pub fn set_size(pct: u32) -> Res<Pending> {
    let _g = lock(&BUSY);
    let phys = state().size.ok_or("could not read the screen resolution")?;
    let before = guarded_apply(size_change(scaled(phys, pct)), &pct.to_string())?;
    Ok(Pending { key: "size", before })
}
pub fn set_density(pct: u32) -> Res<Pending> {
    let _g = lock(&BUSY);
    let phys = state().density.ok_or("could not read the screen DPI")?;
    let before = guarded_apply(density_change(phys * pct.clamp(80, 120) / 100), &pct.to_string())?;
    Ok(Pending { key: "dpi", before })
}
/// Kembali ke resolusi / DPI semula (tanpa hitung mundur).
pub fn reset_screen(key: &str) -> Res<String> {
    let _g = lock(&BUSY);
    let name = if key == "dpi" { "DPI" } else { "Resolution" };
    turn_off(key)?;
    Ok(format!("{name} restored"))
}
pub fn keep() -> Res<String> {
    let _g = lock(&BUSY);
    exec_at(&addr()?, &[KEEP_CMD.into()], 20)?;
    Ok("Kept".into())
}
/// Dipanggil saat hitung mundur habis: HP sudah balik sendiri, samakan catatannya.
pub fn expired(p: &Pending) {
    let _g = lock(&BUSY);
    let mut snap = snapshot();
    match &p.before { Some(v) => snap.set_on(p.key, v), None => { snap.0.remove(&format!("on:{}", p.key)); } }
    let _ = save(&snap);
}

/// Satu yang ditolak tidak boleh menghentikan pemulihan yang lain.
pub fn revert_all() -> Res<String> {
    let _g = lock(&BUSY);
    let a = addr()?;
    exec_at(&a, &[KEEP_CMD.into()], 20)?;
    let mut snap = snapshot();
    let mut failed = 0;
    for key in snap.undo_keys() {
        let Some(u) = snap.undo(&key).map(String::from) else { continue };
        match exec_at(&a, &[undo_line(&u)], 60) {
            Ok(o) if !o.iter().any(|s| s.contains("GAGAL")) => { snap.forget(&key); save(&snap)?; }
            _ => failed += 1,
        }
    }
    if failed > 0 { return Err(format!("{failed} settings could not be restored, try again")); }
    Ok("Everything is back to the original values".into())
}
