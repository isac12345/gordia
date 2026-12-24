package id.gordia.app

/** Pintu ke kode Rust. Semua logika ADB ada di sana. */
object Bridge {
    init { System.loadLibrary("gordia") }

    const val IDLE = 0
    const val SEARCHING = 1
    const val WAIT_CODE = 2
    const val VERIFYING = 3
    const val PAIRED = 4
    const val CONNECTING = 5
    const val FAILED = 7

    @JvmStatic external fun nativeStage(stage: Int, message: String)
    /** Mengembalikan teks kosong kalau sukses, atau pesan gagal. Memblokir. */
    @JvmStatic external fun nativePair(dir: String, code: String, port: Int): String
    @JvmStatic external fun nativeConnect(dir: String, host: String, port: Int): String
    /** 0 = tidak perlu, 1 = tersambung lagi, 2 = cari port lewat mDNS. Memblokir. */
    @JvmStatic external fun nativeReconnect(dir: String): Int
    @JvmStatic external fun nativeBack(): Boolean
}
