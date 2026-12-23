package id.gordia.app

import android.Manifest
import android.app.NativeActivity
import android.app.NotificationManager
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Build
import android.os.Bundle
import android.os.Process
import android.window.OnBackInvokedDispatcher

/** Activity tipis: UI seluruhnya digambar Rust/Slint. */
class GordiaActivity : NativeActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        Bridge.toString() // muat library sebelum NativeActivity memakainya
        super.onCreate(savedInstanceState)
        if (Build.VERSION.SDK_INT >= 33) {
            onBackInvokedDispatcher.registerOnBackInvokedCallback(OnBackInvokedDispatcher.PRIORITY_DEFAULT) {
                if (!Bridge.nativeBack()) moveTaskToBack(true)
            }
        }
    }

    override fun onDestroy() {
        super.onDestroy()
        // UI Slint hanya bisa dibuat sekali per proses, jadi mulai bersih saat dibuka lagi.
        if (isFinishing) {
            stopService(Intent(this, PairingService::class.java))
            Process.killProcess(Process.myPid())
        }
    }

    // Dipanggil dari Rust lewat JNI.
    fun startPairing() = runOnUiThread {
        if (Build.VERSION.SDK_INT >= 33 && checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED) {
            requestPermissions(arrayOf(Manifest.permission.POST_NOTIFICATIONS), 1)
        } else {
            beginPairing()
        }
    }

    fun startConnect() = runOnUiThread { PairingService.start(this, PairingService.CONNECT) }

    fun stopPairing() = runOnUiThread { stopService(Intent(this, PairingService::class.java)) }

    private fun beginPairing() {
        if (!getSystemService(NotificationManager::class.java).areNotificationsEnabled()) {
            Bridge.nativeStage(Bridge.FAILED, "Notifikasi Gordia dimatikan. Nyalakan dulu, atau isi manual.")
            return
        }
        PairingService.start(this, PairingService.PAIR)
    }

    override fun onRequestPermissionsResult(requestCode: Int, permissions: Array<out String>, grantResults: IntArray) {
        super.onRequestPermissionsResult(requestCode, permissions, grantResults)
        if (grantResults.firstOrNull() == PackageManager.PERMISSION_GRANTED) beginPairing()
        else Bridge.nativeStage(Bridge.FAILED, "Izin notifikasi ditolak. Pakai isi manual IP:port.")
    }
}
