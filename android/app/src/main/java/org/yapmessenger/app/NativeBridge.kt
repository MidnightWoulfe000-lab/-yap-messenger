package org.yapmessenger.app

internal object NativeBridge {
    init { System.loadLibrary("yap_android") }
    @JvmStatic external fun execute(request: String, now: Long): String
    // The Flare engine (flare engine specification 5.2). Only the flare thread calls these; see FlareHost.
    @JvmStatic external fun flareOpen(storeCapBytes: Long, bootCount: Int): Long
    @JvmStatic external fun flareClose(handle: Long)
    @JvmStatic external fun flareInput(handle: Long, input: String, blob: ByteArray?, monoMs: Long, wallMs: Long): Boolean
    @JvmStatic external fun flarePoll(handle: Long): ByteArray?
    @JvmStatic external fun flareMedia(handle: Long, flare: String): ByteArray?
    @JvmStatic external fun flareRelease(handle: Long, flare: String, monoMs: Long, wallMs: Long)
}
