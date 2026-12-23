#!/bin/bash
# Pasang APK di emulator, matikan skala animasi, ambil gambar tiap layar.
set -x
APK=android/app/build/outputs/apk/release/app-release.apk
adb logcat -c
# Emulator CI lambat; dialog "not responding" milik sistem menutupi layar.
adb shell settings put global hide_error_dialogs 1
sleep 45
adb shell am broadcast -a android.intent.action.CLOSE_SYSTEM_DIALOGS
adb install -r "$APK"
for k in window_animation_scale transition_animation_scale animator_duration_scale; do adb shell settings put global $k 0; done
adb shell am start -W -n id.gordia.app/.GordiaActivity
read W H < <(adb shell wm size | sed -n 's/.*: \([0-9]*\)x\([0-9]*\).*/\1 \2/p' | tail -1)
tap() { adb shell input tap $(( W * $1 / 1000 )) $(( H * $2 / 1000 )); }
shot() { adb exec-out screencap -p > "shots/$1.png"; }
mkdir -p shots
sleep 12; shot 0-buka
sleep 0.4; shot 0b-buka
tap 500 925; sleep 0.15; shot 1-transisi; sleep 6; shot 2-beranda
sleep 1; shot 2b-beranda
tap 500 935; sleep 5; shot 3-tweak
tap 800 935; sleep 5; shot 4-perangkat
tap 500 935; sleep 3; shot 5a-tweak; adb shell input swipe $((W/2)) $((H*8/10)) $((W/2)) $((H*3/10)) 2000; sleep 4; shot 5-tweak-geser
adb shell pidof id.gordia.app && echo "HASIL LULUS | app tetap hidup" || echo "HASIL GAGAL | app mati"
adb logcat -d | grep -E 'FATAL|panicked|AndroidRuntime|SIGSEGV|SIGABRT|karakter' | tail -30
adb shell dumpsys gfxinfo id.gordia.app | head -20
pip install -q pillow
python3 - <<'PY'
import base64,io,glob,os
from PIL import Image, ImageChops
def diff(a,b):
    a,b=(Image.open(f'shots/{x}.png').convert('RGB') for x in (a,b))
    box=(0,int(a.height*.06),a.width,int(a.height*.4))
    return ImageChops.difference(a.crop(box),b.crop(box)).getbbox() is not None
print('HASIL', 'LULUS' if diff('2-beranda','2b-beranda') else 'GAGAL', '| karakter bergerak saat skala animasi 0')
print('HASIL', 'LULUS' if diff('5a-tweak','5-tweak-geser') else 'GAGAL', '| halaman bisa digulir')
for f in sorted(glob.glob('shots/*.png')):
    im=Image.open(f).convert('RGB'); im.thumbnail((360,800)); o=io.BytesIO(); im.save(o,'JPEG',quality=60)
    print(f'@@SHOT {os.path.basename(f)[:-4]} {base64.b64encode(o.getvalue()).decode()}')
PY
