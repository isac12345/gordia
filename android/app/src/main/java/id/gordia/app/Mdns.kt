package id.gordia.app

import android.content.Context
import android.net.nsd.NsdManager
import android.net.nsd.NsdServiceInfo
import android.os.Handler
import android.os.Looper
import java.net.InetAddress
import java.net.InetSocketAddress
import java.net.NetworkInterface
import java.net.ServerSocket

/** Cari port Wireless debugging milik HP ini sendiri lewat mDNS. */
class Mdns(context: Context, private val type: String, private val found: (String, Int) -> Unit) {
    private val nsd = context.getSystemService(NsdManager::class.java)
    private val main = Handler(Looper.getMainLooper())
    private val queue = ArrayDeque<NsdServiceInfo>()
    private var resolving = false
    private var stopped = false

    private val listener = object : NsdManager.DiscoveryListener {
        override fun onDiscoveryStarted(serviceType: String) {}
        override fun onDiscoveryStopped(serviceType: String) {}
        override fun onStartDiscoveryFailed(serviceType: String, errorCode: Int) {}
        override fun onStopDiscoveryFailed(serviceType: String, errorCode: Int) {}
        override fun onServiceLost(info: NsdServiceInfo) {}
        override fun onServiceFound(info: NsdServiceInfo) {
            main.post { queue.add(info); next() }
        }
    }

    fun start() = nsd.discoverServices(type, NsdManager.PROTOCOL_DNS_SD, listener)

    fun stop() {
        if (stopped) return
        stopped = true
        runCatching { nsd.stopServiceDiscovery(listener) }
    }

    /** Android lama hanya sanggup satu resolve sekaligus, jadi diantrekan. */
    @Suppress("DEPRECATION")
    private fun next() {
        if (resolving || stopped) return
        val info = queue.removeFirstOrNull() ?: return
        resolving = true
        nsd.resolveService(info, object : NsdManager.ResolveListener {
            override fun onResolveFailed(info: NsdServiceInfo, errorCode: Int) {
                main.post { resolving = false; next() }
            }

            override fun onServiceResolved(info: NsdServiceInfo) {
                main.post {
                    resolving = false
                    val host = info.host
                    if (!stopped && host != null && isLocal(host) && inUse(info.port)) found(host.hostAddress ?: "127.0.0.1", info.port)
                    next()
                }
            }
        })
    }

    private fun isLocal(address: InetAddress): Boolean = runCatching {
        NetworkInterface.getNetworkInterfaces().toList().any { nic ->
            nic.inetAddresses.toList().any { it.address.contentEquals(address.address) }
        }
    }.getOrDefault(false)

    /** Port yang tidak bisa kita pakai berarti sedang didengarkan adbd. */
    private fun inUse(port: Int): Boolean = try {
        ServerSocket().use { it.bind(InetSocketAddress("127.0.0.1", port), 1) }
        false
    } catch (e: java.io.IOException) {
        true
    }
}
