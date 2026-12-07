package org.yapmessenger.app

import android.content.Context
import java.io.File

/**
 * Keeps the stack trace of the last crash in a small file, so a tester can send it from
 * Settings, Network and connections, Advanced: it is added to the end of the nearby log when that is copied.
 * It holds the exception types, their short messages and the code locations: no message text is added.
 */
internal object CrashLog {
    private const val FILE = "last-crash.txt"
    private const val EXIT_FILE = "last-exit.txt"
    private const val LIMIT = 6000
    @Volatile private var installed = false

    /** Safe to call more than once. Passes every crash on to the handler that was there before. */
    fun install(context: Context) {
        if (installed) return
        val directory = context.applicationContext?.filesDir ?: return
        synchronized(this) {
            if (installed) return
            installed = true
            recordLastExit(context, directory)
            val previous = Thread.getDefaultUncaughtExceptionHandler()
            Thread.setDefaultUncaughtExceptionHandler { thread, error ->
                runCatching { File(directory, FILE).writeText(format(System.currentTimeMillis(), thread.name, error)) }
                if (previous != null) previous.uncaughtException(thread, error) else throw error
            }
        }
    }

    /**
     * Crashes that kill the process without reaching the handler above (native crashes, "did not start in time"
     * for a service, being stopped for using too much) are only known to Android. Android 11 and later keeps the
     * reason; this saves the newest bad one, on its own thread so start-up never waits for it.
     */
    private fun recordLastExit(context: Context, directory: File) {
        if (android.os.Build.VERSION.SDK_INT < 30) return
        Thread({
            runCatching {
                val manager = context.applicationContext.getSystemService(android.app.ActivityManager::class.java) ?: return@runCatching
                val bad = manager.getHistoricalProcessExitReasons(context.packageName, 0, 8).firstOrNull { exitIsBad(it.reason) } ?: return@runCatching
                val saved = File(directory, EXIT_FILE)
                val stamp = "crash: exit at ${bad.timestamp}"
                if (saved.isFile && saved.readText().startsWith(stamp)) return@runCatching
                val date = java.text.SimpleDateFormat("yyyy-MM-dd HH:mm:ss", java.util.Locale.UK).format(java.util.Date(bad.timestamp))
                saved.writeText("$stamp\ncrash: Android recorded the last bad exit: ${exitName(bad.reason)} on $date; ${bad.description.orEmpty().take(300)}\n")
            }
        }, "yap-exit-reason").apply { isDaemon = true }.start()
    }

    internal fun exitIsBad(reason: Int): Boolean = reason in setOf(
        android.app.ApplicationExitInfo.REASON_CRASH, android.app.ApplicationExitInfo.REASON_CRASH_NATIVE,
        android.app.ApplicationExitInfo.REASON_ANR, android.app.ApplicationExitInfo.REASON_INITIALIZATION_FAILURE,
        android.app.ApplicationExitInfo.REASON_SIGNALED, android.app.ApplicationExitInfo.REASON_EXCESSIVE_RESOURCE_USAGE,
        android.app.ApplicationExitInfo.REASON_LOW_MEMORY)

    private fun exitName(reason: Int) = when (reason) {
        android.app.ApplicationExitInfo.REASON_CRASH -> "java crash"
        android.app.ApplicationExitInfo.REASON_CRASH_NATIVE -> "native crash"
        android.app.ApplicationExitInfo.REASON_ANR -> "not responding"
        android.app.ApplicationExitInfo.REASON_INITIALIZATION_FAILURE -> "failed to start"
        android.app.ApplicationExitInfo.REASON_SIGNALED -> "killed by a signal"
        android.app.ApplicationExitInfo.REASON_EXCESSIVE_RESOURCE_USAGE -> "used too many resources"
        android.app.ApplicationExitInfo.REASON_LOW_MEMORY -> "low memory"
        else -> "reason $reason"
    }

    /** The last crash, and Android's own record of the last bad exit, as "crash:" lines; empty when there is neither. */
    fun text(context: Context): String = runCatching {
        val directory = context.applicationContext.filesDir
        listOf(FILE, EXIT_FILE).mapNotNull { name -> File(directory, name).takeIf { it.isFile }?.readText()?.takeIf { it.isNotBlank() } }.joinToString("")
    }.getOrDefault("")

    /** The nearby log followed by the last crash, if any. */
    fun withLog(context: Context, log: String): String {
        val crash = text(context)
        return if (crash.isEmpty()) log else log + "\n" + crash
    }

    internal fun format(atMs: Long, thread: String, error: Throwable): String {
        val trace = java.io.StringWriter().also { error.printStackTrace(java.io.PrintWriter(it)) }.toString().trim()
        val clipped = if (trace.length > LIMIT) trace.take(LIMIT) + "\n... (cut)" else trace
        val date = java.text.SimpleDateFormat("yyyy-MM-dd HH:mm:ss", java.util.Locale.UK).format(java.util.Date(atMs))
        return clipped.lines().mapIndexed { i, line ->
            if (i == 0) "crash: $date on thread $thread: $line" else "crash: $line"
        }.joinToString("\n") + "\n"
    }
}
