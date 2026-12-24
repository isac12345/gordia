package id.gordia.app

import android.Manifest
import android.app.NativeActivity
import android.app.NotificationManager
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.os.Process
import android.window.OnBackInvokedDispatcher
import kotlin.concurrent.thread

/** Activity tipis: UI seluruhnya digambar Rust/Slint. */
class GordiaActivity : NativeActivity() {
    private val main = Handler(Looper.getMainLooper())
    private var search: Mdns? = null
    private var reconnecting = false

    override fun onResume() {
        super.onResume()
        reconnect()
    }

    /** Sambung lagi tanpa notifikasi: alamat lama dulu, lalu cari port lewat mDNS. Juga dipanggil dari Rust. */
    fun reconnect() = runOnUiThread {
        if (!reconnecting && !PairingService.running) {
            reconnecting = true
            val dir = filesDir.absolutePath
            thread {
                val result = Bridge.nativeReconnect(dir)
                main.post { if (result == 2) searchPort(dir) else reconnecting = false }
            }
        }
    }

    private fun searchPort(dir: String) {
        var busy = false
        var over = false
        fun finish() {
            over = true
            search?.stop()
            search = null
            reconnecting = false
        }
        search = Mdns(this, "_adb-tls-connect._tcp") { host, port ->
            if (busy || over) return@Mdns
            busy = true
            thread {
                val error = Bridge.nativeConnect(dir, host, port)
                main.post {
                    busy = false
                    if (error.isEmpty()) finish()
                }
            }
        }.also { it.start() }
        main.postDelayed({
            if (!over) {
                finish()
                Bridge.nativeStage(Bridge.FAILED, "Could not reconnect. Turn on Wireless debugging, then connect again.")
            }
        }, 15_000)
    }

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
            Bridge.nativeStage(Bridge.FAILED, "Gordia notifications are off. Turn them on, or enter the details manually.")
            return
        }
        PairingService.start(this, PairingService.PAIR)
    }

    override fun onRequestPermissionsResult(requestCode: Int, permissions: Array<out String>, grantResults: IntArray) {
        super.onRequestPermissionsResult(requestCode, permissions, grantResults)
        if (grantResults.firstOrNull() == PackageManager.PERMISSION_GRANTED) beginPairing()
        else Bridge.nativeStage(Bridge.FAILED, "Notification permission denied. Enter IP:port manually.")
    }
}
