package org.yapmessenger.app

import androidx.core.content.FileProvider

/**
 * Shares the decrypted copies in `cache/shared` with the app the person picks. It is its own class
 * because the debug build already declares a plain FileProvider for updates, and one class cannot be
 * declared twice in a manifest.
 */
class SharedFileProvider : FileProvider()
