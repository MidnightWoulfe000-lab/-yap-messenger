package org.yapmessenger.app

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class CrashLogTest {
    @Test
    fun everyLineStartsWithCrash() {
        val text = CrashLog.format(0L, "main", IllegalStateException("boom"))
        assertTrue(text.startsWith("crash: "))
        assertTrue(text.contains("on thread main: java.lang.IllegalStateException: boom"))
        assertTrue(text.trimEnd().lines().all { it.startsWith("crash: ") })
    }

    @Test
    fun longTracesAreCut() {
        var error: Throwable = RuntimeException("x".repeat(20_000))
        error = RuntimeException(error)
        val text = CrashLog.format(0L, "t", error)
        assertTrue(text.length < 9_000)
        assertTrue(text.contains("(cut)"))
    }

    @Test
    fun formatEndsWithNewline() {
        assertEquals('\n', CrashLog.format(0L, "t", RuntimeException("a")).last())
    }

    @Test
    fun aLibraryThatCannotLoadIsAnExceptionNotAnError() {
        // On the JVM the native library is missing: an Error unless nativeInternetCall turns it into an exception.
        val failure = runCatching { nativeInternetCall("internet_ready", org.json.JSONObject()) }.exceptionOrNull()
        assertTrue(failure is IllegalStateException)
    }
}
