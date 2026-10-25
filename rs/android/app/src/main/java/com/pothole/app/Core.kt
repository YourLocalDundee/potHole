package com.pothole.app

/**
 * libpothole.so (rs/crates/ffi), one call per action. Each takes and gives the plain bytes [Wire] reads and writes;
 * every answer starts with 0, or 1 and an error message.
 */
object Core {
    init {
        System.loadLibrary("pothole")
    }

    /** Opens the state files kept in [filesDir]; gives the states on the phone. */
    @JvmStatic external fun open(filesDir: String): ByteArray

    /** Checks and keeps a downloaded state file; gives the states on the phone. */
    @JvmStatic external fun importState(path: String): ByteArray

    /** One search: the request [Search.request] writes, the answer [Search.read] reads. */
    @JvmStatic external fun search(request: ByteArray): ByteArray
}
