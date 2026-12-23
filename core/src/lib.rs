//! Logika murni Gordia: catatan nilai asli dan daftar perubahan. Tanpa jaringan, tanpa UI.
pub mod catalog;
use std::collections::BTreeMap;

pub const ANIM_KEYS: [&str; 3] = ["window_animation_scale", "transition_animation_scale", "animator_duration_scale"];

/// Catatan di HP. `u:<kunci>` = perintah mengembalikan (dicatat sekali), `on:<kunci>` = sedang aktif.
#[derive(Default, Debug, PartialEq, Clone)]
pub struct Snapshot(pub BTreeMap<String, String>);

impl Snapshot {
    pub fn parse(s: &str) -> Self {
        Self(s.lines().filter_map(|l| l.split_once('=')).map(|(k, v)| (k.into(), v.into())).collect())
    }
    pub fn dump(&self) -> String { self.0.iter().map(|(k, v)| format!("{k}={v}\n")).collect() }
    /// Hanya catatan pertama yang disimpan, supaya nilai asli tidak tertimpa.
    pub fn remember(&mut self, key: &str, undo: &str) {
        self.0.entry(format!("u:{key}")).or_insert_with(|| undo.replace(['\n', '\r'], " "));
    }
    pub fn set_on(&mut self, key: &str, value: &str) { self.0.insert(format!("on:{key}"), value.into()); }
    pub fn on(&self, key: &str) -> Option<&str> { self.0.get(&format!("on:{key}")).map(String::as_str) }
    pub fn undo(&self, key: &str) -> Option<&str> { self.0.get(&format!("u:{key}")).map(String::as_str) }
    pub fn forget(&mut self, key: &str) {
        self.0.remove(&format!("u:{key}"));
        self.0.remove(&format!("on:{key}"));
    }
    pub fn undo_keys(&self) -> Vec<String> { self.0.keys().filter_map(|k| k.strip_prefix("u:")).map(Into::into).collect() }
    pub fn active_count(&self) -> usize { self.0.keys().filter(|k| k.starts_with("on:")).count() }
}

/// Satu perubahan di HP: baca nilai lama, terapkan, dan cara membalikkannya.
pub struct Change {
    pub key: String,
    pub read: Vec<String>,
    pub apply: Vec<String>,
    undo: Box<dyn Fn(&[String]) -> String + Send>,
}
impl Change {
    pub fn new(key: impl Into<String>, read: Vec<String>, apply: Vec<String>, undo: impl Fn(&[String]) -> String + Send + 'static) -> Self {
        Self { key: key.into(), read, apply, undo: Box::new(undo) }
    }
    /// `values` = keluaran perintah `read`, urutannya sama.
    pub fn undo_cmd(&self, values: &[String]) -> String { (self.undo)(values) }
}

pub fn quote(s: &str) -> String { format!("'{}'", s.replace('\'', "'\\''")) }

/// Perintah mengembalikan satu nilai `settings` / `device_config`.
pub fn put_back(tool: &str, ns: &str, key: &str, original: &str) -> String {
    let o = original.trim();
    if o.is_empty() || o == "null" { format!("{tool} delete {ns} {key}") } else { format!("{tool} put {ns} {key} {}", quote(o)) }
}

fn line_after<'a>(out: &'a str, label: &str) -> Option<&'a str> {
    out.lines().find_map(|l| l.trim().strip_prefix(label)).map(str::trim)
}
fn parse_size(s: &str) -> Option<(u32, u32)> {
    let (w, h) = s.split_once('x')?;
    Some((w.parse().ok()?, h.parse().ok()?))
}
pub fn physical_size(out: &str) -> Option<(u32, u32)> { line_after(out, "Physical size:").and_then(parse_size) }
pub fn physical_density(out: &str) -> Option<u32> { line_after(out, "Physical density:")?.parse().ok() }

/// Turun `pct` persen (0..=50), dibulatkan ke angka genap.
pub fn scaled((w, h): (u32, u32), pct: u32) -> (u32, u32) {
    let f = 100 - pct.min(50);
    let even = |v: u32| (v * f + 50) / 100 & !1;
    (even(w), even(h))
}

pub fn anim_change(scale: f32) -> Change {
    let s = scale.clamp(0.0, 2.0);
    Change::new(
        "anim",
        ANIM_KEYS.iter().map(|k| format!("settings get global {k}")).collect(),
        ANIM_KEYS.iter().map(|k| format!("settings put global {k} {s:.1}")).collect(),
        |v| ANIM_KEYS.iter().zip(v).map(|(k, o)| put_back("settings", "global", k, o)).collect::<Vec<_>>().join(" && "),
    )
}

pub fn size_change(size: (u32, u32)) -> Change {
    Change::new("size", vec!["wm size".into()], vec![format!("wm size {}x{}", size.0, size.1)], |v| {
        match v.first().and_then(|o| line_after(o, "Override size:")).and_then(parse_size) {
            Some((w, h)) => format!("wm size {w}x{h}"),
            None => "wm size reset".into(),
        }
    })
}

pub fn density_change(dpi: u32) -> Change {
    Change::new("dpi", vec!["wm density".into()], vec![format!("wm density {}", dpi.clamp(120, 640))], |v| {
        match v.first().and_then(|o| line_after(o, "Override density:")).and_then(|d| d.parse::<u32>().ok()) {
            Some(d) => format!("wm density {d}"),
            None => "wm density reset".into(),
        }
    })
}

pub const DNS: [(&str, &str); 3] = [("Cloudflare", "one.one.one.one"), ("Google", "dns.google"), ("AdGuard", "dns.adguard-dns.com")];

pub fn dns_change(i: usize) -> Option<Change> {
    let (_, host) = *DNS.get(i)?;
    Some(Change::new(
        "dns",
        vec!["settings get global private_dns_mode".into(), "settings get global private_dns_specifier".into()],
        vec![
            format!("settings put global private_dns_specifier {host}"),
            "settings put global private_dns_mode hostname".into(),
        ],
        |v| {
            let at = |i: usize| v.get(i).map_or("", |s| s.as_str());
            [put_back("settings", "global", "private_dns_specifier", at(1)), put_back("settings", "global", "private_dns_mode", at(0))].join(" && ")
        },
    ))
}

/// Pengaman jalan di HP: balik sendiri setelah 15 detik walau app mati.
/// `token` membedakan percobaan, supaya pengaman lama tidak membatalkan percobaan baru.
pub fn guarded(apply: &str, back: &str, token: u64) -> String {
    let f = "/data/local/tmp/gordia_pending";
    let script = format!("sleep 15; if [ \"$(cat {f} 2>/dev/null)\" = {token} ]; then rm -f {f}; {back}; fi");
    format!("echo {token} > {f}; nohup sh -c {} </dev/null >/dev/null 2>&1 & {apply}", quote(&script))
}
pub const KEEP_CMD: &str = "rm -f /data/local/tmp/gordia_pending";

#[cfg(test)]
mod tests {
    use super::*;
    fn s(v: &[&str]) -> Vec<String> { v.iter().map(|x| x.to_string()).collect() }

    #[test]
    fn downscale_10() { assert_eq!(scaled((720, 1600), 10), (648, 1440)); }
    #[test]
    fn original_is_recorded_once() {
        let mut snap = Snapshot::default();
        snap.remember("anim", "a");
        snap.remember("anim", "b");
        assert_eq!(Snapshot::parse(&snap.dump()).undo("anim"), Some("a"));
    }
    #[test]
    fn anim_undo_restores_or_deletes() {
        let u = anim_change(0.5).undo_cmd(&s(&["1.0\n", "null", "0"]));
        assert!(u.contains("settings put global window_animation_scale '1.0'"));
        assert!(u.contains("settings delete global transition_animation_scale"));
        assert!(u.contains("settings put global animator_duration_scale '0'"));
    }
    #[test]
    fn size_and_density_keep_user_override() {
        assert_eq!(size_change((1, 1)).undo_cmd(&s(&["Physical size: 1080x2400\nOverride size: 900x2000\n"])), "wm size 900x2000");
        assert_eq!(size_change((1, 1)).undo_cmd(&s(&["Physical size: 1080x2400\n"])), "wm size reset");
        assert_eq!(density_change(300).undo_cmd(&s(&["Physical density: 320\n"])), "wm density reset");
    }
    #[test]
    fn guard_is_quoted() {
        let c = guarded("wm size 1x1", "wm size reset", 7);
        assert!(c.starts_with("echo 7 > ") && c.ends_with("& wm size 1x1") && c.contains("wm size reset; fi'"));
    }
}
