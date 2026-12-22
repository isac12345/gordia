use std::collections::BTreeMap;

pub const ANIM_KEYS: [&str; 3] = ["window_animation_scale", "transition_animation_scale", "animator_duration_scale"];
const WM: &str = "wm_override";

/// Nilai asli. Tiap kunci hanya dicatat sekali.
#[derive(Default, Debug, PartialEq)]
pub struct Snapshot(pub BTreeMap<String, String>);

impl Snapshot {
    pub fn parse(s: &str) -> Self {
        Self(s.lines().filter_map(|l| l.split_once('=')).map(|(k, v)| (k.into(), v.into())).collect())
    }
    pub fn dump(&self) -> String { self.0.iter().map(|(k, v)| format!("{k}={v}\n")).collect() }
    pub fn record(&mut self, k: &str, v: &str) { self.0.entry(k.into()).or_insert_with(|| v.trim().into()); }
    pub fn record_wm(&mut self, out: &str) { let o = wm_line(out, "Override size:").unwrap_or_default(); self.record(WM, &o); }
    pub fn restore(&self) -> Vec<String> {
        self.0.iter().filter_map(|(k, v)| {
            if k == WM {
                Some(if valid_size(v) { format!("wm size {v}") } else { "wm size reset".into() })
            } else if !ANIM_KEYS.contains(&k.as_str()) {
                None
            } else if v == "null" || v.is_empty() {
                Some(format!("settings delete global {k}"))
            } else {
                v.parse::<f32>().ok().map(|n| format!("settings put global {k} {n}"))
            }
        }).collect()
    }
}

fn wm_line(out: &str, label: &str) -> Option<String> {
    out.lines().find_map(|l| l.trim().strip_prefix(label)).map(|v| v.trim().to_string())
}
fn valid_size(s: &str) -> bool {
    s.split_once('x').is_some_and(|(w, h)| w.parse::<u32>().is_ok() && h.parse::<u32>().is_ok())
}
pub fn physical_size(out: &str) -> Option<(u32, u32)> {
    let v = wm_line(out, "Physical size:")?;
    let (w, h) = v.split_once('x')?;
    Some((w.parse().ok()?, h.parse().ok()?))
}
/// Turun `pct` persen (0..=50), dibulatkan ke angka genap.
pub fn scaled((w, h): (u32, u32), pct: u32) -> (u32, u32) {
    let f = 100 - pct.min(50);
    let even = |v: u32| (v * f + 50) / 100 & !1;
    (even(w), even(h))
}
pub fn anim_cmds(scale: f32) -> Vec<String> {
    let s = scale.clamp(0.0, 2.0);
    ANIM_KEYS.iter().map(|k| format!("settings put global {k} {s:.1}")).collect()
}
/// Pengaman jalan di HP: balik sendiri setelah 15 detik walau app mati.
pub fn resize_cmd((w, h): (u32, u32), back: &str) -> String {
    format!("touch /data/local/tmp/gordia_pending; nohup sh -c 'sleep 15; [ -f /data/local/tmp/gordia_pending ] && {back}' >/dev/null 2>&1 & wm size {w}x{h}")
}
pub const KEEP_CMD: &str = "rm -f /data/local/tmp/gordia_pending";

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn downscale_10() { assert_eq!(scaled((720, 1600), 10), (648, 1440)); }
    #[test]
    fn original_recorded_once_and_restored() {
        let mut s = Snapshot::default();
        s.record(ANIM_KEYS[0], "1.0\n");
        s.record(ANIM_KEYS[0], "0.5");
        s.record(ANIM_KEYS[1], "null");
        s.record_wm("Physical size: 720x1600\n");
        let back = Snapshot::parse(&s.dump()).restore();
        assert!(back.contains(&"settings put global window_animation_scale 1".to_string()));
        assert!(back.contains(&"settings delete global transition_animation_scale".to_string()));
        assert!(back.contains(&"wm size reset".to_string()));
    }
    #[test]
    fn keeps_user_override() {
        let mut s = Snapshot::default();
        s.record_wm("Physical size: 1080x2400\nOverride size: 900x2000\n");
        assert_eq!(s.restore(), vec!["wm size 900x2000"]);
    }
}
