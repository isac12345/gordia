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
        running = true
        val manager = getSystemService(NotificationManager::class.java)
        manager.deleteNotificationChannel("pairing")
        // Hanya permintaan kode yang boleh muncul sebagai popup; sisanya senyap.
        for ((id, name, importance) in listOf(
            Triple(CHANNEL_CODE, "Pairing code", NotificationManager.IMPORTANCE_HIGH),
            Triple(CHANNEL, "Connection", NotificationManager.IMPORTANCE_LOW),
        )) {
            val channel = NotificationChannel(id, name, importance)
            channel.setSound(null, null)
            channel.setShowBadge(false)
            manager.createNotificationChannel(channel)
        }
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        // startForegroundService wajib dijawab dengan startForeground.
        startForeground(ID, current ?: build("Preparing…", ""))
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
        show("Looking for the pairing service…", "Open \"Pair device with pairing code\".")
        Bridge.nativeStage(Bridge.SEARCHING, "Looking for the pairing service… Open \"Pair device with pairing code\".")
        mdns = Mdns(this, "_adb-tls-pairing._tcp") { _, port -> if (mine == round) askCode(port) }.also { it.start() }
        main.postDelayed({ if (mine == round) fail("Pairing service not found. Try again or enter it manually.") }, 120_000)
    }

    private fun askCode(port: Int) {
        val reply = Intent(this, PairingService::class.java).setAction(CODE).putExtra("port", port)
        val mutable = if (Build.VERSION.SDK_INT >= 31) PendingIntent.FLAG_MUTABLE else 0
        val pending = PendingIntent.getForegroundService(this, 1, reply, mutable or PendingIntent.FLAG_UPDATE_CURRENT)
        val input = RemoteInput.Builder(KEY).setLabel("6-digit pairing code").build()
        val action = Notification.Action.Builder(null, "Enter code", pending).addRemoteInput(input).build()
        show("Enter the pairing code", "The 6-digit code from the Wireless debugging dialog.", action)
        Bridge.nativeStage(Bridge.WAIT_CODE, "Service found. Enter the code in the Gordia notification.")
    }

    private fun submit(code: String, port: Int) {
        if (code.length != 6 || !code.all { it in '0'..'9' }) return fail("The code must be 6 digits.")
        val mine = next()
        show("Checking the code…", "")
        Bridge.nativeStage(Bridge.VERIFYING, "Checking the code…")
        val dir = filesDir.absolutePath
        thread {
            val error = Bridge.nativePair(dir, code, port)
            main.post {
                if (mine != round) return@post
                if (error.isEmpty()) {
                    Bridge.nativeStage(Bridge.PAIRED, "Paired. Connecting…")
                    searchConnect()
                } else {
                    fail("Pairing failed: $error")
                }
            }
        }
    }

    private fun searchConnect() {
        val mine = next()
        show("Connecting device…", "")
        Bridge.nativeStage(Bridge.CONNECTING, "Looking for the Wireless debugging port…")
        var busy = false
        mdns = Mdns(this, "_adb-tls-connect._tcp") { host, port ->
            if (mine != round || busy) return@Mdns
            busy = true
            val dir = filesDir.absolutePath
            thread {
                val error = Bridge.nativeConnect(dir, host, port)
                main.post {
                    if (mine != round) return@post
                    if (error.isEmpty()) done("Device connected", "Go back to Gordia.")
                    else fail("Could not connect: $error. Did you pair first?")
                }
            }
        }.also { it.start() }
        main.postDelayed({ if (mine == round && !busy) fail("Port not found. Make sure Wireless debugging is on.") }, 30_000)
    }

    private fun command(action: String, request: Int): PendingIntent = PendingIntent.getForegroundService(
        this, request, Intent(this, PairingService::class.java).setAction(action), PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
    )

    private fun build(title: String, text: String, action: Notification.Action? = null, ongoing: Boolean = true): Notification {
        val open = PendingIntent.getActivity(this, 0, Intent(this, GordiaActivity::class.java), PendingIntent.FLAG_IMMUTABLE)
        val builder = Notification.Builder(this, if (action != null) CHANNEL_CODE else CHANNEL)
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
        if (ongoing) builder.addAction(Notification.Action.Builder(null, "Cancel", command(STOP, 2)).build())
        else builder.addAction(Notification.Action.Builder(null, "Try again", command(PAIR, 3)).build())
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
        getSystemService(NotificationManager::class.java).notify(ID + 1, build("Failed", message, ongoing = false))
        end()
    }

    private fun done(title: String, text: String) {
        next()
        val notification = Notification.Builder(this, CHANNEL).setSmallIcon(R.drawable.ic_stat_gordia)
            .setContentTitle(title).setContentText(text).setTimeoutAfter(4000).setAutoCancel(true).build()
        getSystemService(NotificationManager::class.java).notify(ID + 1, notification)
        end()
    }

    private fun end() {
        next()
        current = null
        stopForeground(STOP_FOREGROUND_REMOVE)
        stopSelf()
    }

    /** Batas waktu shortService di Android 14. */
    override fun onTimeout(startId: Int) = fail("Pairing timed out. Try again.")

    override fun onDestroy() {
        next()
        running = false
        super.onDestroy()
    }

    companion object {
        const val PAIR = "id.gordia.app.PAIR"
        const val CODE = "id.gordia.app.CODE"
        const val CONNECT = "id.gordia.app.CONNECT"
        const val STOP = "id.gordia.app.STOP"
        private const val CHANNEL = "connection"
        private const val CHANNEL_CODE = "pairing_code"
        @Volatile var running = false
            private set
        private const val KEY = "code"
        private const val ID = 41

        fun start(context: Context, action: String) {
            context.startForegroundService(Intent(context, PairingService::class.java).setAction(action))
        }
    }
}
