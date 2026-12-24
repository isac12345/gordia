//! Daftar tweak. Tweak saklar global = satu baris di ALL; tweak per-app di APP_ACTIONS.
use crate::{put_back, quote, Change};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Brand { Samsung, Xiaomi, Vivo, Oppo, Transsion, Other }
impl Brand {
    pub fn detect(manufacturer: &str) -> Brand {
        let m = manufacturer.trim().to_ascii_lowercase();
        if m.contains("samsung") { Brand::Samsung }
        else if ["xiaomi", "redmi", "poco"].iter().any(|b| m.contains(b)) { Brand::Xiaomi }
        else if ["vivo", "iqoo"].iter().any(|b| m.contains(b)) { Brand::Vivo }
        else if ["oppo", "oneplus", "realme"].iter().any(|b| m.contains(b)) { Brand::Oppo }
        else if ["infinix", "tecno", "itel", "transsion"].iter().any(|b| m.contains(b)) { Brand::Transsion }
        else { Brand::Other }
    }
    pub fn name(self) -> &'static str {
        match self { Brand::Samsung => "Samsung", Brand::Xiaomi => "Xiaomi", Brand::Vivo => "vivo", Brand::Oppo => "Oppo/OnePlus/Realme", Brand::Transsion => "Infinix/Tecno/itel", Brand::Other => "Other" }
    }
}

/// Hasil pemeriksaan HP saat tersambung.
#[derive(Clone, Debug)]
pub struct Device {
    pub manufacturer: String,
    pub sdk: u32,
    pub max_hz: u32,
    /// Paket yang terpasang dan aktif.
    pub enabled: Vec<String>,
    pub gpu_driver: bool,
}

#[derive(Clone, Copy)]
pub enum Kind {
    Setting(&'static str, &'static str, &'static str), // namespace, key, nilai nyala
    Config(&'static str, &'static str, &'static str),  // device_config
    Prop(&'static str, &'static str),                  // setprop debug.*
    Cmd(&'static str, &'static str),                   // nyala, mati (tak bisa dibaca balik)
    Disable(&'static [&'static str]),                  // matikan paket bawaan (bisa diaktifkan lagi)
    Refresh,                                           // kunci refresh rate tertinggi
}
#[derive(Clone, Copy)]
pub struct Tweak { pub id: &'static str, pub name: &'static str, pub desc: &'static str, pub kind: Kind, pub brand: Option<Brand>, pub extreme: bool }

const fn t(id: &'static str, name: &'static str, desc: &'static str, kind: Kind) -> Tweak { Tweak { id, name, desc, kind, brand: None, extreme: false } }
const fn x(id: &'static str, name: &'static str, desc: &'static str, kind: Kind) -> Tweak { Tweak { id, name, desc, kind, brand: None, extreme: true } }
const fn b(brand: Brand, id: &'static str, name: &'static str, desc: &'static str, kind: Kind) -> Tweak { Tweak { id, name, desc, kind, brand: Some(brand), extreme: false } }
use Kind::*;

pub const ALL: &[Tweak] = &[
    t("blur", "Disable blur", "Less GPU load in system panels", Setting("global", "disable_window_blurs", "1")),
    t("refresh", "Lock high refresh", "Force the highest screen Hz", Refresh),
    t("freezer", "Freeze cached apps", "Pauses apps in the background", Setting("global", "cached_apps_freezer", "enabled")),
    t("phantom", "Relax phantom process limit", "Child processes get killed less", Config("activity_manager", "max_phantom_processes", "2147483647")),
    t("wifiscan", "Disable Wi-Fi scanning", "No scans while Wi-Fi is off", Setting("global", "wifi_scan_always_enabled", "0")),
    t("blescan", "Disable BLE scanning", "No background Bluetooth scans", Setting("global", "ble_scan_always_enabled", "0")),
    t("headsup", "Disable heads-up popups", "No banners while gaming", Setting("global", "heads_up_notifications_enabled", "0")),
    t("dnd", "Do Not Disturb", "Silence all interruptions", Cmd("cmd notification set_dnd on", "cmd notification set_dnd off")),
    t("fb", "Disable built-in Facebook", "Preinstalled installer and services", Disable(&["com.facebook.appmanager", "com.facebook.services", "com.facebook.system"])),
    b(Brand::Samsung, "sem", "Samsung: CPU response", "Community source", Setting("global", "sem_enhanced_cpu_responsiveness", "1")),
    b(Brand::Samsung, "rdp", "Samsung: performance limit", "Community source", Setting("global", "restricted_device_performance", "0,0")),
    b(Brand::Samsung, "bixby", "Samsung: disable Bixby", "Built-in assistant", Disable(&["com.samsung.android.bixby.agent"])),
    b(Brand::Xiaomi, "msa", "Xiaomi: disable ads & analytics", "MIUI MSA and Analytics", Disable(&["com.miui.msa.global", "com.miui.analytics"])),
    b(Brand::Vivo, "vbrowser", "vivo: disable stock browser", "vivo Browser", Disable(&["com.vivo.browser"])),
    b(Brand::Oppo, "hbrowser", "Oppo: disable stock browser", "HeyTap Browser", Disable(&["com.heytap.browser"])),
    b(Brand::Transsion, "phoenix", "Transsion: disable Phoenix", "Phoenix Browser", Disable(&["com.transsion.phoenix"])),
    x("fixed", "Fixed performance", "Steady clocks, runs warmer", Cmd("cmd power set-fixed-performance-mode-enabled true", "cmd power set-fixed-performance-mode-enabled false")),
    x("thermal", "Fake thermal", "Danger: ignores heat throttling", Cmd("cmd thermalservice override-status 0", "cmd thermalservice reset")),
    x("vulkan", "Force Vulkan", "Some apps may crash", Prop("debug.hwui.renderer", "skiavk")),
];

impl Tweak {
    pub fn find(id: &str) -> Option<&'static Tweak> { ALL.iter().find(|t| t.id == id) }
    /// Alasan dikunci di HP ini, atau None kalau bisa dipakai.
    pub fn locked(&self, d: &Device) -> Option<String> {
        if let Some(b) = self.brand {
            if Brand::detect(&d.manufacturer) != b { return Some(format!("{} only", b.name())); }
        }
        match self.kind {
            Refresh if d.max_hz <= 60 => Some("This screen is 60 Hz".into()),
            Disable(pkgs) if !pkgs.iter().any(|p| d.enabled.iter().any(|e| e == p)) => Some("Not on this phone".into()),
            _ => None,
        }
    }
    pub fn change(&'static self, d: &Device) -> Change {
        let key = self.id;
        match self.kind {
            Setting(n, k, v) => Change::new(key, vec![format!("settings get {n} {k}")], vec![format!("settings put {n} {k} {v}")],
                move |o| put_back("settings", n, k, o.first().map_or("", |s| s))),
            Config(n, k, v) => Change::new(key, vec![format!("device_config get {n} {k}")], vec![format!("device_config put {n} {k} {v}")],
                move |o| put_back("device_config", n, k, o.first().map_or("", |s| s))),
            Prop(k, v) => Change::new(key, vec![format!("getprop {k}")], vec![format!("setprop {k} {v}")],
                move |o| format!("setprop {k} {}", quote(o.first().map_or("", |s| s.trim())))),
            Cmd(on, off) => Change::new(key, vec![], vec![on.into()], move |_| off.into()),
            Disable(pkgs) => {
                let found: Vec<&str> = pkgs.iter().copied().filter(|p| d.enabled.iter().any(|e| e == p)).collect();
                let undo = found.iter().map(|p| format!("pm enable {p}")).collect::<Vec<_>>().join(" && ");
                Change::new(key, vec![], found.iter().map(|p| format!("pm disable-user --user 0 {p}")).collect(), move |_| undo.clone())
            }
            Refresh => {
                let hz = d.max_hz;
                Change::new(key,
                    vec!["settings get system min_refresh_rate".into(), "settings get system peak_refresh_rate".into()],
                    vec![format!("settings put system peak_refresh_rate {hz}.0"), format!("settings put system min_refresh_rate {hz}.0")],
                    |o| {
                        let at = |i: usize| o.get(i).map_or("", |s| s.as_str());
                        [put_back("settings", "system", "min_refresh_rate", at(0)), put_back("settings", "system", "peak_refresh_rate", at(1))].join(" && ")
                    })
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum AppKind { GameMode, Downscale, Angle, GpuDriver, Compile, NoBackground, Disable }
pub struct AppAction { pub id: &'static str, pub name: &'static str, pub desc: &'static str, pub kind: AppKind, pub min_sdk: u32 }
pub const APP_ACTIONS: &[AppAction] = &[
    AppAction { id: "gamemode", name: "Performance Game Mode", desc: "Only works on supported games", kind: AppKind::GameMode, min_sdk: 31 },
    AppAction { id: "gscale", name: "Downscale game to 70%", desc: "Lighter game rendering", kind: AppKind::Downscale, min_sdk: 31 },
    AppAction { id: "angle", name: "Use ANGLE", desc: "One app only; may cause glitches", kind: AppKind::Angle, min_sdk: 30 },
    AppAction { id: "driver", name: "Latest GPU driver", desc: "Needs an updatable GPU driver", kind: AppKind::GpuDriver, min_sdk: 30 },
    AppAction { id: "compile", name: "Full compile", desc: "Faster app launch, uses storage", kind: AppKind::Compile, min_sdk: 30 },
    AppAction { id: "nobg", name: "Restrict background", desc: "Notifications may be delayed", kind: AppKind::NoBackground, min_sdk: 30 },
    AppAction { id: "disable", name: "Disable app", desc: "Debloat; can be re-enabled", kind: AppKind::Disable, min_sdk: 30 },
];

/// Nama paket dimasukkan ke shell, jadi hanya karakter aman yang diterima.
pub fn valid_package(p: &str) -> bool {
    p.contains('.') && !p.starts_with('-') && p.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'.' || c == b'_') && p != "id.gordia.app"
}

impl AppAction {
    pub fn find(id: &str) -> Option<&'static AppAction> { APP_ACTIONS.iter().find(|a| a.id == id) }
    pub fn locked(&self, d: &Device) -> Option<String> {
        if d.sdk < self.min_sdk { return Some("Needs Android 12+".into()); }
        if self.kind == AppKind::GpuDriver && !d.gpu_driver { return Some("Not supported on this phone".into()); }
        None
    }
    /// Kunci catatan. ANGLE dan driver memakai setelan global, jadi satu kunci untuk semua app.
    pub fn key(&self, pkg: &str) -> String {
        match self.kind { AppKind::Angle | AppKind::GpuDriver => self.id.into(), _ => format!("{}:{pkg}", self.id) }
    }
    pub fn change(&self, pkg: &str) -> Option<Change> {
        if !valid_package(pkg) { return None; }
        let (key, p) = (self.key(pkg), pkg.to_string());
        let gget = |k: &str| format!("settings get global {k}");
        Some(match self.kind {
            AppKind::GameMode => Change::new(key, vec![], vec![format!("cmd game mode performance {p}")], move |_| format!("cmd game mode standard {p}")),
            AppKind::Downscale => Change::new(key, vec![format!("device_config get game_overlay {p}")],
                vec![format!("device_config put game_overlay {p} mode=2,downscaleFactor=0.7:mode=3,downscaleFactor=0.7"), format!("cmd game mode performance {p}")],
                move |o| format!("{} && {{ cmd game mode standard {p} || true; }}", put_back("device_config", "game_overlay", &p, o.first().map_or("", |s| s)))),
            AppKind::Angle => Change::new(key, vec![gget("angle_gl_driver_selection_pkgs"), gget("angle_gl_driver_selection_values")],
                vec![format!("settings put global angle_gl_driver_selection_pkgs {p}"), "settings put global angle_gl_driver_selection_values angle".into()],
                |o| {
                    let at = |i: usize| o.get(i).map_or("", |s| s.as_str());
                    [put_back("settings", "global", "angle_gl_driver_selection_pkgs", at(0)), put_back("settings", "global", "angle_gl_driver_selection_values", at(1))].join(" && ")
                }),
            AppKind::GpuDriver => Change::new(key, vec![gget("updatable_driver_production_opt_in_apps")],
                vec![format!("settings put global updatable_driver_production_opt_in_apps {p}")],
                |o| put_back("settings", "global", "updatable_driver_production_opt_in_apps", o.first().map_or("", |s| s))),
            AppKind::Compile => Change::new(key, vec![], vec![format!("cmd package compile -m speed -f {p}")], move |_| format!("cmd package compile -m verify -f {p}")),
            AppKind::NoBackground => Change::new(key, vec![format!("cmd appops get {p} RUN_ANY_IN_BACKGROUND")],
                vec![format!("cmd appops set {p} RUN_ANY_IN_BACKGROUND ignore")],
                move |o| {
                    let out = o.first().map_or("", |s| s);
                    let mode = ["ignore", "deny"].into_iter().find(|m| out.contains(&format!("RUN_ANY_IN_BACKGROUND: {m}"))).unwrap_or("allow");
                    format!("cmd appops set {p} RUN_ANY_IN_BACKGROUND {mode}")
                }),
            AppKind::Disable => Change::new(key, vec![], vec![format!("pm disable-user --user 0 {p}")], move |_| format!("pm enable {p}")),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn dev(maker: &str) -> Device {
        Device { manufacturer: maker.into(), sdk: 34, max_hz: 90, enabled: vec!["com.miui.analytics".into()], gpu_driver: false }
    }
    #[test]
    fn brand_tweaks_are_locked_elsewhere() {
        assert_eq!(Brand::detect("INFINIX MOBILITY LIMITED"), Brand::Transsion);
        assert!(Tweak::find("sem").unwrap().locked(&dev("itel")).is_some());
        assert!(Tweak::find("sem").unwrap().locked(&dev("samsung")).is_none());
        assert!(Tweak::find("msa").unwrap().locked(&dev("Xiaomi")).is_none());
        assert!(Tweak::find("blur").unwrap().locked(&dev("apa saja")).is_none());
    }
    #[test]
    fn disable_only_touches_installed() {
        let c = Tweak::find("msa").unwrap().change(&dev("Xiaomi"));
        assert_eq!(c.apply, vec!["pm disable-user --user 0 com.miui.analytics"]);
        assert_eq!(c.undo_cmd(&[]), "pm enable com.miui.analytics");
    }
    #[test]
    fn background_limit_restores_to_allow() {
        let c = AppAction::find("nobg").unwrap().change("com.a.b").unwrap();
        let none = vec!["No operations.\nDefault mode: allow".to_string()];
        assert_eq!(c.undo_cmd(&none), "cmd appops set com.a.b RUN_ANY_IN_BACKGROUND allow");
        let was = vec!["RUN_ANY_IN_BACKGROUND: ignore".to_string()];
        assert_eq!(c.undo_cmd(&was), "cmd appops set com.a.b RUN_ANY_IN_BACKGROUND ignore");
    }
    #[test]
    fn rejects_shell_injection() {
        for bad in ["a.b;reboot", "a.b c", "$(x).y", "id.gordia.app", "-f.x"] { assert!(!valid_package(bad), "{bad}"); }
        assert!(valid_package("com.mobile.legends"));
    }
    #[test]
    fn ids_are_unique() {
        let mut ids: Vec<_> = ALL.iter().map(|t| t.id).chain(APP_ACTIONS.iter().map(|a| a.id)).chain(["anim", "size", "dpi", "dns"]).collect();
        let n = ids.len();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), n);
    }
}
