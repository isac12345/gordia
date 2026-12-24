use libadb::keys::rsa::rand_core::OsRng;
use libadb::keys::{store, AdbKey, KeyName};
use libadb::tls::{TlsClientConfig, TlsIdentity};
use libadb::transport::runtime::{Runtime, Tokio};
use libadb::transport::tls::MaybeTls;
use libadb::{Connection, ConnectionConfig, Feature, HostBanner};
use std::path::Path;
use std::sync::{mpsc, Mutex, OnceLock};
use std::time::Duration;

pub type Res<T> = Result<T, String>;
fn e(x: impl std::fmt::Display) -> String { x.to_string() }

fn split(addr: &str) -> Res<(&str, u16)> {
    let (h, p) = addr.trim().rsplit_once(':').ok_or("use the IP:port format")?;
    Ok((h, p.parse().map_err(|_| "invalid port".to_string())?))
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
    if code.len() != 6 || !code.bytes().all(|b| b.is_ascii_digit()) { return Err("the code must be 6 digits".into()); }
    let (host, port) = split(addr)?;
    let (key, tls) = key(dir)?;
    let mut t = MaybeTls::plain(<Tokio as Runtime>::connect_tcp(host, port).await.map_err(e)?);
    libadb::pairing::pair(&mut t, &tls, &key, code, &mut OsRng).await.map_err(e)?;
    Ok(())
}
/// Awalan pesan kalau sambungannya yang bermasalah (bukan perintahnya ditolak).
pub const LOST: &str = "Connection lost";

struct Job { dir: std::path::PathBuf, addr: String, cmds: Vec<String>, secs: u64, reply: mpsc::Sender<Res<Vec<String>>> }

/// Jalankan perintah berurutan. Koneksinya disimpan dan dipakai lagi: tiap koneksi baru membuat
/// Android memunculkan notifikasi "Wireless debugging connected".
pub fn run(dir: &Path, addr: &str, cmds: &[String], secs: u64) -> Res<Vec<String>> {
    static WORKER: OnceLock<Mutex<mpsc::Sender<Job>>> = OnceLock::new();
    let worker = WORKER.get_or_init(|| {
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || work(rx));
        Mutex::new(tx)
    });
    let (reply, answer) = mpsc::channel();
    let job = Job { dir: dir.into(), addr: addr.into(), cmds: cmds.to_vec(), secs, reply };
    worker.lock().unwrap_or_else(|x| x.into_inner()).send(job).map_err(|_| LOST.to_string())?;
    answer.recv().map_err(|_| LOST.to_string())?
}

fn work(jobs: mpsc::Receiver<Job>) {
    let Ok(rt) = tokio::runtime::Builder::new_current_thread().enable_all().build() else { return };
    let mut link = None;
    let mut linked = String::new();
    let mut rx = vec![0u8; 64 * 1024];
    let lost = |x: String| format!("{LOST}: {x}");
    for job in jobs {
        let done = rt.block_on(async {
            // Koneksi lama dites dulu; kalau sudah mati (atau alamatnya ganti), sambung ulang.
            let mut alive = false;
            if linked == job.addr {
                if let Some(conn) = link.as_mut() {
                    alive = matches!(tokio::time::timeout(Duration::from_secs(3), libadb::shell::v2::exec(conn, "true", &mut rx)).await, Ok(Ok(_)));
                }
            }
            if !alive {
                link = None;
                let conn = tokio::time::timeout(Duration::from_secs(12), async {
                    let (host, port) = split(&job.addr)?;
                    let (key, tls) = key(&job.dir)?;
                    let t = MaybeTls::plain(<Tokio as Runtime>::connect_tcp(host, port).await.map_err(e)?);
                    Connection::connect_tls(t, key, HostBanner::Features(&[Feature::ShellV2]), ConnectionConfig::new(), &tls).await.map_err(e)
                }).await.map_err(|_| lost("timed out".into()))?.map_err(lost)?;
                link = Some(conn);
                linked = job.addr.clone();
            }
            let Some(conn) = link.as_mut() else { return Err(LOST.to_string()) };
            tokio::time::timeout(Duration::from_secs(job.secs), async {
                let mut out = Vec::new();
                for c in &job.cmds {
                    let r = libadb::shell::v2::exec(conn, c, &mut rx).await.map_err(|x| lost(e(x)))?;
                    if r.exit_code != 0 {
                        // Satu baris saja: jejak Java yang panjang tidak berguna di layar.
                        let text = if r.stderr.is_empty() { &r.stdout } else { &r.stderr };
                        let why: String = String::from_utf8_lossy(text).lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with("at ") && !l.starts_with("Exception occurred")).take(1).collect::<String>().chars().take(120).collect();
                        return Err(format!("the phone refused: {why}"));
                    }
                    out.push(String::from_utf8_lossy(&r.stdout).into_owned());
                }
                Ok(out)
            }).await.unwrap_or_else(|_| Err("timed out".into()))
        });
        if done.as_ref().is_err_and(|x| x.starts_with(LOST) || x == "timed out") { link = None; }
        let _ = job.reply.send(done);
    }
}
