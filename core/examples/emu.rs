//! Uji semua tweak di HP/emulator lewat `adb shell` (uid shell, sama seperti Wireless debugging, tanpa root).
//! Untuk tiap tweak: baca nilai asli, pasang, baca lagi, kembalikan, pastikan sama dengan semula.
use gordia_core::catalog::{Device, Kind, ALL, APP_ACTIONS};
use gordia_core::*;
use std::{process::Command, thread::sleep, time::Duration};

fn sh(cmd: &str) -> (bool, String) {
    let o = Command::new("adb").args(["shell", cmd]).output().expect("adb");
    let text = format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
    (o.status.success(), text.trim().to_string())
}
fn read(cmds: &[String]) -> Vec<String> { cmds.iter().map(|c| sh(c).1).collect() }
fn short(s: &str) -> String { s.replace('\n', " / ").chars().take(160).collect() }

struct Report { fail: u32 }
impl Report {
    fn line(&mut self, ok: bool, name: &str, note: &str) {
        if !ok { self.fail += 1; }
        println!("HASIL {} | {name} | {}", if ok { "LULUS" } else { "GAGAL" }, short(note));
    }
    fn cycle(&mut self, name: &str, c: Change) {
        let before = read(&c.read);
        let undo = c.undo_cmd(&before);
        for a in &c.apply {
            let (ok, out) = sh(a);
            if !ok {
                sh(&undo);
                // Penolakan yang memang tergantung perangkat / app, app menampilkan alasannya.
                if out.contains("not supported by") || out.contains("Power HAL") { println!("HASIL LEWAT | {name} | tidak didukung di sini: {}", short(&out)); return; }
                return self.line(false, name, &format!("pasang ditolak: {a} -> {out}"));
            }
            if !out.is_empty() { println!("  keluaran: {}", short(&out)); }
        }
        sleep(Duration::from_millis(500));
        let applied = read(&c.read);
        let changed = c.read.is_empty() || applied != before;
        let (_, out) = sh(&format!("{{ {undo}; }} || echo GAGAL"));
        sleep(Duration::from_millis(500));
        let after = read(&c.read);
        if out.contains("GAGAL") { return self.line(false, name, &format!("undo ditolak: {out}")); }
        let same = if name == "nobg" { !after.iter().any(|s| s.contains(": ignore") || s.contains(": deny") || s.contains(": default")) } else { after == before };
        if !same { return self.line(false, name, &format!("undo tidak sama: {before:?} != {after:?}")); }
        if !changed { println!("  catatan: nilai tidak berubah setelah dipasang ({before:?})"); }
        self.line(true, name, &format!("asli {before:?}, terpasang {applied:?}"));
    }
}

fn main() {
    let id = sh("id").1;
    assert!(id.contains("uid=2000"), "bukan user shell: {id}");
    let sdk: u32 = sh("getprop ro.build.version.sdk").1.parse().unwrap();
    println!("HP uji: API {sdk}, {id}");
    let enabled: Vec<String> = sh("pm list packages -e").1.lines().filter_map(|l| l.trim().strip_prefix("package:")).map(String::from).collect();
    let mut r = Report { fail: 0 };

    for t in ALL {
        // Tweak khusus merek dicoba perintahnya juga, seolah-olah HP-nya cocok.
        let dev = Device { manufacturer: t.brand.map_or("x", |b| b.name()).replace("Infinix/Tecno/itel", "itel"), sdk, max_hz: 90, enabled: enabled.clone(), gpu_driver: true };
        if let Kind::Disable(p) = t.kind {
            if !p.iter().any(|p| enabled.iter().any(|e| e == p)) { println!("HASIL LEWAT | {} | paketnya tidak ada di emulator", t.id); continue; }
        }
        r.cycle(t.id, t.change(&dev));
    }
    r.cycle("anim 0.5", anim_change(0.5));
    r.cycle("dns", dns_change(0).unwrap());

    let size = physical_size(&sh("wm size").1).expect("wm size");
    let dpi = physical_density(&sh("wm density").1).expect("wm density");
    r.cycle("resolusi 20%", size_change(scaled(size, 20)));
    r.cycle("dpi 90%", density_change(dpi * 90 / 100));

    // Pengaman 15 detik harus jalan sendiri walau koneksi adb sudah ditutup.
    for (name, keep) in [("pengaman balik otomatis", false), ("pertahankan", true)] {
        let c = size_change(scaled(size, 20));
        let back = c.undo_cmd(&read(&c.read));
        let (ok, out) = sh(&guarded(&c.apply.join(" && "), &back, 42));
        let during = sh("wm size").1;
        if keep { sh(KEEP_CMD); }
        sleep(Duration::from_secs(19));
        let later = sh("wm size").1;
        let good = ok && during.contains("Override") && later.contains("Override") == keep;
        r.line(good, name, &format!("saat dipasang: {during} ; 19 dtk kemudian: {later} {out}"));
        sh("wm size reset");
    }

    let pkg = ["com.google.android.apps.maps", "com.google.android.youtube", "com.android.chrome", "com.google.android.calendar", "com.android.camera2"]
        .into_iter().find(|p| enabled.iter().any(|e| e == p)).expect("tidak ada app uji");
    println!("App uji: {pkg}");
    for a in APP_ACTIONS {
        let dev = Device { manufacturer: "x".into(), sdk, max_hz: 60, enabled: enabled.clone(), gpu_driver: true };
        if a.locked(&dev).is_some() { println!("HASIL LEWAT | {} | butuh Android lebih baru", a.id); continue; }
        r.cycle(a.id, a.change(pkg).unwrap());
    }
    println!("TOTAL GAGAL: {}", r.fail);
}
