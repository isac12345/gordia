#!/bin/bash
# Nyalakan server TLS adbd (Wireless debugging) di emulator, daftarkan kunci uji, lalu jalankan contoh `link`.
set -x
D=$(mktemp -d)
adb keygen "$D/adbkey"
adb root; adb wait-for-device; sleep 3
adb push "$D/adbkey.pub" /data/local/tmp/key.pub
adb shell 'mkdir -p /data/misc/adb; { cat /data/local/tmp/key.pub; echo; } >> /data/misc/adb/adb_keys; chown system:shell /data/misc/adb/adb_keys; chmod 640 /data/misc/adb/adb_keys; setprop persist.adb.tls_server.enable 1'
sleep 3
adb unroot; adb wait-for-device
bash ci/tls-forward.sh
./target/debug/examples/link "$D" 37000 || echo "HASIL GAGAL | contoh link berhenti"
adb forward --remove-all
