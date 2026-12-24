#!/bin/bash
# Port TLS adbd berganti tiap adbd hidup lagi. Shell tidak boleh membaca propertinya, jadi ambil dari logcat.
sleep 5
PORT=$(adb logcat -d -s adbd | sed -n 's/.*adb wifi started on port \([0-9]*\).*/\1/p' | tail -1)
echo "port TLS: $PORT"
adb forward tcp:37000 tcp:$PORT
