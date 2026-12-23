use libadb::keys::rsa::rand_core::OsRng;
use libadb::keys::{store, AdbKey, KeyName};
use libadb::tls::{TlsClientConfig, TlsIdentity};
use libadb::transport::runtime::{Runtime, Tokio};
use libadb::transport::tls::MaybeTls;
use libadb::{Connection, ConnectionConfig, Feature, HostBanner};
use std::path::Path;

pub type Res<T> = Result<T, String>;
fn e(x: impl std::fmt::Display) -> String { x.to_string() }

fn split(addr: &str) -> Res<(&str, u16)> {
    let (h, p) = addr.trim().rsplit_once(':').ok_or("format harus IP:port")?;
    Ok((h, p.parse().map_err(|_| "port salah".to_string())?))
}
fn key(dir: &Path) -> Res<(AdbKey, TlsClientConfig)> {
    // store::load_or_generate memakai hard link, yang ditolak Android: tulis sendiri.
    let name = KeyName::new("gordia@android").map_err(e)?;
    let path = dir.join("adbkey");
    let key = if path.exists() {
        store::load(dir, &mut OsRng, name).map_err(e)?
    } else {
        let k = AdbKey::generate(&mut OsRng, name).map_err(e)?;
        let tmp = dir.join("adbkey.tmp");
        std::fs::write(&tmp, k.to_pkcs8_pem().map_err(e)?.as_bytes()).map_err(e)?;
        std::fs::rename(&tmp, &path).map_err(e)?;
        k
    };
    let id = TlsIdentity::from_key(&key, &mut OsRng).map_err(e)?;
    let tls = TlsClientConfig::adb(&id).map_err(e)?;
    Ok((key, tls))
}
pub async fn pair(dir: &Path, addr: &str, code: &str) -> Res<()> {
    let code = code.trim();
    if code.len() != 6 || !code.bytes().all(|b| b.is_ascii_digit()) { return Err("kode harus 6 digit".into()); }
    let (host, port) = split(addr)?;
    let (key, tls) = key(dir)?;
    let mut t = MaybeTls::plain(<Tokio as Runtime>::connect_tcp(host, port).await.map_err(e)?);
    libadb::pairing::pair(&mut t, &tls, &key, code, &mut OsRng).await.map_err(e)?;
    Ok(())
}
/// Jalankan perintah berurutan dalam satu koneksi.
pub async fn run(dir: &Path, addr: &str, cmds: &[String]) -> Res<Vec<String>> {
    let (host, port) = split(addr)?;
    let (key, tls) = key(dir)?;
    let t = MaybeTls::plain(<Tokio as Runtime>::connect_tcp(host, port).await.map_err(e)?);
    let mut conn = Connection::connect_tls(t, key, HostBanner::Features(&[Feature::ShellV2]), ConnectionConfig::new(), &tls).await.map_err(e)?;
    let mut rx = vec![0u8; 64 * 1024];
    let mut out = Vec::new();
    for c in cmds {
        let r = libadb::shell::v2::exec(&mut conn, c, &mut rx).await.map_err(e)?;
        if r.exit_code != 0 {
            // Satu baris saja: jejak Java yang panjang tidak berguna di layar.
            let text = if r.stderr.is_empty() { &r.stdout } else { &r.stderr };
            let why: String = String::from_utf8_lossy(text).lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with("at ") && !l.starts_with("Exception occurred")).take(1).collect::<String>().chars().take(120).collect();
            return Err(format!("ditolak HP: {why}"));
        }
        out.push(String::from_utf8_lossy(&r.stdout).into_owned());
    }
    Ok(out)
}
