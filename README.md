# Gordia

Tweak Android tanpa root lewat Wireless debugging. UI dan logika ditulis di Rust (Slint); Kotlin hanya untuk notifikasi pairing dan mDNS.

## Build
Push ke GitHub, buka tab **Actions > APK**, unduh artifact `gordia-apk`.

Tanda tangan: isi secret `GORDIA_KEYSTORE_B64`, `GORDIA_STORE_PASSWORD`, `GORDIA_KEY_ALIAS` untuk kunci tetap.
Tanpa secret, kunci disimpan di cache Actions (bisa hilang kalau lama tidak build; saat itu harus uninstall dulu).

## Pakai
1. Nyalakan Wi-Fi dan Wireless debugging.
2. Gordia > Hubungkan > Pairing lewat notifikasi, buka "Pair device with pairing code", ketik kode di notifikasi.
3. Berikutnya cukup "Hubungkan otomatis".

Kembalikan ke nilai asli sebelum uninstall.

## Catatan
- Daftar tweak: `core/src/catalog.rs`. Warna dan waktu animasi: `app/ui/theme.slint`.
- `vendor/i-slint-backend-android-activity` adalah Slint 1.19.1 dengan satu perubahan: animasi tidak ikut "skala animasi 0" milik HP.
- Slint punya syarat lisensi sendiri (GPL / Royalty-free dengan atribusi); cek sebelum APK disebar.
