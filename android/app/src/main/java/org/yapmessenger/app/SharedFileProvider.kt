package org.yapmessenger.app

import androidx.core.content.FileProvider

/**
 * Shares the decrypted copies in `cache/shared` with the app the person picks. It is its own class
 * because the debug build already declares a plain FileProvider for updates, and one class cannot be
 * declared twice in a manifest.
 *
 * Android creates a provider every time the process starts, before any screen or service, so this is
 * also where the crash log is installed (the manifest declares no Application class).
 */
class SharedFileProvider : FileProvider() {
    override fun onCreate(): Boolean {
        context?.let { CrashLog.install(it) }
        return super.onCreate()
    }
}
