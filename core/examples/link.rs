//! Uji sambungan ADB aplikasi (`app/src/adb.rs`) ke adbd emulator lewat TLS, jalur yang sama dengan di HP.
//! Argumen: folder kunci (berisi `adbkey`) dan port TLS adbd (sudah di-forward ke localhost).
#[path = "../../app/src/adb.rs"]
#[allow(dead_code)]
mod adb;
use std::{path::PathBuf, process::Command, time::Duration};

/// Port lokal semua koneksi yang sedang tersambung ke `port`.
fn sockets(port: u16) -> Vec<String> {
    let tcp = std::fs::read_to_string("/proc/self/net/tcp").unwrap_or_default();
    tcp.lines().filter_map(|l| {
        let f: Vec<&str> = l.split_whitespace().collect();
        (f.len() > 3 && f[3] == "01" && f[2].ends_with(&format!(":{port:04X}"))).then(|| f[1].to_string())
    }).collect()
}

fn main() {
    let mut args = std::env::args().skip(1);
    let dir = PathBuf::from(args.next().expect("folder"));
    let port: u16 = args.next().expect("port").parse().unwrap();
    let addr = format!("127.0.0.1:{port}");
    let run = |c: &str| adb::run(&dir, &addr, &[c.to_string()], 30);
    let mut fail = 0;
    let mut check = |ok: bool, name: &str, note: String| {
        if !ok { fail += 1; }
        println!("HASIL {} | {name} | {note}", if ok { "LULUS" } else { "GAGAL" });
    };

    let first = run("id");
    check(first.as_ref().is_ok_and(|o| o[0].contains("uid=2000")), "sambung TLS sebagai shell", format!("{first:?}"));
    let before = sockets(port);
    let many = (0..5).all(|i| run(&format!("echo {i}")).is_ok_and(|o| o[0].trim() == i.to_string()));
    let after = sockets(port);
    check(many && before.len() == 1 && before == after, "satu koneksi dipakai terus", format!("{before:?} -> {after:?}"));

    let refused = run("echo tidak boleh >&2; exit 3");
    check(refused.as_ref().is_err_and(|e| e == "the phone refused: tidak boleh"), "perintah ditolak", format!("{refused:?}"));
    check(run("echo ok").is_ok() && sockets(port) == before, "koneksi tetap setelah ditolak", String::new());

    // Proses di latar (pengaman 15 detik) harus tetap jalan setelah perintahnya selesai.
    let _ = run("rm -f /data/local/tmp/g; nohup sh -c 'sleep 3; echo jalan > /data/local/tmp/g' </dev/null >/dev/null 2>&1 & true");
    std::thread::sleep(Duration::from_secs(6));
    let late = run("cat /data/local/tmp/g");
    check(late.as_ref().is_ok_and(|o| o[0].trim() == "jalan"), "proses latar bertahan", format!("{late:?}"));

    // Alamat yang mati harus dilaporkan sebagai putus, lalu alamat benar tersambung lagi.
    let dead = adb::run(&dir, "127.0.0.1:1", &["id".to_string()], 10);
    check(dead.as_ref().is_err_and(|e| e.starts_with(adb::LOST)), "alamat mati = putus", format!("{dead:?}"));
    check(run("echo ok").is_ok(), "tersambung lagi", String::new());

    // adbd mati lalu hidup lagi: koneksi lama ketahuan mati dan disambung ulang.
    for arg in ["root", "wait-for-device", "unroot", "wait-for-device"] {
        let _ = Command::new("adb").arg(arg).status();
    }
    let _ = Command::new("bash").arg("ci/tls-forward.sh").status();
    let again = run("echo ok");
    check(again.is_ok(), "tersambung lagi setelah adbd restart", format!("{again:?}"));
    println!("TOTAL GAGAL: {fail}");
}
