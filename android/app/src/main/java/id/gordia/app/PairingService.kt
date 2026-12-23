package id.gordia.app

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.RemoteInput
import android.app.Service
import android.content.Context
import android.content.Intent
import android.os.Build
import android.os.Handler
import android.os.IBinder
import android.os.Looper
import kotlin.concurrent.thread

/** Notifikasi pairing + pencarian port. Pairing dan koneksinya dikerjakan Rust. */
class PairingService : Service() {
    private val main = Handler(Looper.getMainLooper())
    private var mdns: Mdns? = null
    /** Naik setiap langkah baru, supaya hasil langkah lama diabaikan. */
    private var round = 0
    private var current: Notification? = null

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onCreate() {
        super.onCreate()
        val channel = NotificationChannel(CHANNEL, "Pairing", NotificationManager.IMPORTANCE_HIGH)
        channel.setSound(null, null)
        channel.setShowBadge(false)
        getSystemService(NotificationManager::class.java).createNotificationChannel(channel)
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        // startForegroundService wajib dijawab dengan startForeground.
        startForeground(ID, current ?: build("Menyiapkan…", ""))
        when (intent?.action) {
            PAIR -> searchPairing()
            CODE -> {
                val code = RemoteInput.getResultsFromIntent(intent)?.getCharSequence(KEY)?.toString()?.trim().orEmpty()
                submit(code, intent.getIntExtra("port", 0))
            }
            CONNECT -> searchConnect()
            else -> end()
        }
        return START_NOT_STICKY
    }

    private fun next(): Int {
        main.removeCallbacksAndMessages(null)
        mdns?.stop()
        mdns = null
        return ++round
    }

    private fun searchPairing() {
        val mine = next()
        show("Mencari layanan pairing…", "Buka \"Pair device with pairing code\".")
        Bridge.nativeStage(Bridge.SEARCHING, "Mencari layanan pairing… Buka \"Pair device with pairing code\".")
        mdns = Mdns(this, "_adb-tls-pairing._tcp") { _, port -> if (mine == round) askCode(port) }.also { it.start() }
        main.postDelayed({ if (mine == round) fail("Layanan pairing tidak ditemukan. Coba lagi atau isi manual.") }, 120_000)
    }

    private fun askCode(port: Int) {
        val reply = Intent(this, PairingService::class.java).setAction(CODE).putExtra("port", port)
        val mutable = if (Build.VERSION.SDK_INT >= 31) PendingIntent.FLAG_MUTABLE else 0
        val pending = PendingIntent.getForegroundService(this, 1, reply, mutable or PendingIntent.FLAG_UPDATE_CURRENT)
        val input = RemoteInput.Builder(KEY).setLabel("Kode pairing 6 digit").build()
        val action = Notification.Action.Builder(null, "Ketik kode", pending).addRemoteInput(input).build()
        show("Masukkan kode pairing", "Kode 6 digit dari dialog Wireless debugging.", action)
        Bridge.nativeStage(Bridge.WAIT_CODE, "Layanan ditemukan. Isi kode di notifikasi Gordia.")
    }

    private fun submit(code: String, port: Int) {
        if (code.length != 6 || !code.all { it in '0'..'9' }) return fail("Kode harus 6 digit.")
        val mine = next()
        show("Mencocokkan kode…", "")
        Bridge.nativeStage(Bridge.VERIFYING, "Mencocokkan kode…")
        val dir = filesDir.absolutePath
        thread {
            val error = Bridge.nativePair(dir, code, port)
            main.post {
                if (mine != round) return@post
                if (error.isEmpty()) {
                    Bridge.nativeStage(Bridge.PAIRED, "Pairing berhasil. Menghubungkan…")
                    searchConnect()
                } else {
                    fail("Pairing gagal: $error")
                }
            }
        }
    }

    private fun searchConnect() {
        val mine = next()
        show("Menghubungkan perangkat…", "")
        Bridge.nativeStage(Bridge.CONNECTING, "Mencari port Wireless debugging…")
        var busy = false
        mdns = Mdns(this, "_adb-tls-connect._tcp") { host, port ->
            if (mine != round || busy) return@Mdns
            busy = true
            val dir = filesDir.absolutePath
            thread {
                val error = Bridge.nativeConnect(dir, host, port)
                main.post {
                    if (mine != round) return@post
                    if (error.isEmpty()) done("Perangkat terhubung", "Kembali ke Gordia.")
                    else fail("Gagal terhubung: $error. Sudah pairing?")
                }
            }
        }.also { it.start() }
        main.postDelayed({ if (mine == round && !busy) fail("Port tidak ditemukan. Pastikan Wireless debugging aktif.") }, 30_000)
    }

    private fun command(action: String, request: Int): PendingIntent = PendingIntent.getForegroundService(
        this, request, Intent(this, PairingService::class.java).setAction(action), PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
    )

    private fun build(title: String, text: String, action: Notification.Action? = null, ongoing: Boolean = true): Notification {
        val open = PendingIntent.getActivity(this, 0, Intent(this, GordiaActivity::class.java), PendingIntent.FLAG_IMMUTABLE)
        val builder = Notification.Builder(this, CHANNEL)
            .setSmallIcon(R.drawable.ic_stat_gordia)
            .setColor(0xFFE5485D.toInt())
            .setContentTitle(title)
            .setContentText(text)
            .setStyle(Notification.BigTextStyle().bigText(text))
            .setContentIntent(open)
            .setOnlyAlertOnce(action == null)
            .setOngoing(ongoing)
            .setAutoCancel(!ongoing)
        if (action != null) builder.addAction(action)
        if (ongoing) builder.addAction(Notification.Action.Builder(null, "Batalkan", command(STOP, 2)).build())
        else builder.addAction(Notification.Action.Builder(null, "Coba lagi", command(PAIR, 3)).build())
        return builder.build()
    }

    private fun show(title: String, text: String, action: Notification.Action? = null) {
        val notification = build(title, text, action)
        current = notification
        getSystemService(NotificationManager::class.java).notify(ID, notification)
    }

    private fun fail(message: String) {
        next()
        Bridge.nativeStage(Bridge.FAILED, message)
        val notification = build("Gagal", message, ongoing = false)
        end()
        getSystemService(NotificationManager::class.java).notify(ID + 1, notification)
    }

    private fun done(title: String, text: String) {
        next()
        val notification = Notification.Builder(this, CHANNEL).setSmallIcon(R.drawable.ic_stat_gordia)
            .setContentTitle(title).setContentText(text).setTimeoutAfter(4000).setAutoCancel(true).build()
        end()
        getSystemService(NotificationManager::class.java).notify(ID + 1, notification)
    }

    private fun end() {
        next()
        current = null
        stopForeground(STOP_FOREGROUND_REMOVE)
        stopSelf()
    }

    /** Batas waktu shortService di Android 14. */
    override fun onTimeout(startId: Int) = fail("Waktu pairing habis. Coba lagi.")

    override fun onDestroy() {
        next()
        super.onDestroy()
    }

    companion object {
        const val PAIR = "id.gordia.app.PAIR"
        const val CODE = "id.gordia.app.CODE"
        const val CONNECT = "id.gordia.app.CONNECT"
        const val STOP = "id.gordia.app.STOP"
        private const val CHANNEL = "pairing"
        private const val KEY = "code"
        private const val ID = 41

        fun start(context: Context, action: String) {
            context.startForegroundService(Intent(context, PairingService::class.java).setAction(action))
        }
    }
}
