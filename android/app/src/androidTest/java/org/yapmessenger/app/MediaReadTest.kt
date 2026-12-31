package org.yapmessenger.app

import android.content.ContentUris
import android.content.ContentValues
import android.content.Context
import android.graphics.Bitmap
import android.net.Uri
import android.os.Build
import android.os.ParcelFileDescriptor
import android.os.SystemClock
import android.provider.MediaStore
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import java.io.File

/** The grid's real source: the phone's own gallery, read with the permission the manifest now declares. */
@RunWith(AndroidJUnit4::class)
class MediaReadTest {
    @Test fun theLatestPhotoInTheGalleryIsFoundOnceAccessIsGranted() {
        val context = InstrumentationRegistry.getInstrumentation().targetContext
        // Granted for the rest of the run: the other tests give the sheet their own answers, so none of them depends on this.
        mediaPermissions().forEach { InstrumentationRegistry.getInstrumentation().uiAutomation.grantRuntimePermission(context.packageName, it) }
        val name = "yap-grid-test-${System.nanoTime()}.png"
        val uri = if (Build.VERSION.SDK_INT >= 29) addToGallery(context, name) else addToGalleryAsShell(context, name)
        try {
            assertTrue("access is granted", mediaAccess(context) != MediaAccess.None)
            val found = loadRecentMedia(context)
            assertTrue("the new picture is in the list", found.any { it.uri == uri })
            assertTrue("newest first", found.zipWithNext().all { (a, b) -> a.addedAt >= b.addedAt })
            assertTrue("a tile can be made from it", loadTile(context, found.first { it.uri == uri }, 128) != null)
        } finally {
            if (Build.VERSION.SDK_INT >= 29) context.contentResolver.delete(uri, null, null) else shell("content delete --uri $uri")
        }
    }

    private fun writePicture(out: java.io.OutputStream) {
        Bitmap.createBitmap(16, 16, Bitmap.Config.ARGB_8888).compress(Bitmap.CompressFormat.PNG, 100, out)
    }

    private fun addToGallery(context: Context, name: String): Uri {
        val values = ContentValues().apply {
            put(MediaStore.Images.Media.DISPLAY_NAME, name)
            put(MediaStore.Images.Media.MIME_TYPE, "image/png")
            put(MediaStore.Images.Media.RELATIVE_PATH, "Pictures/YapTest")
        }
        val uri = context.contentResolver.insert(MediaStore.Images.Media.EXTERNAL_CONTENT_URI, values)!!
        context.contentResolver.openOutputStream(uri)!!.use(::writePicture)
        return uri
    }

    /**
     * Before Android 10 an app can only add to the gallery with the storage write permission, which Yap rightly does not
     * declare. The shell puts the picture there instead, and the media scanner lists it.
     */
    private fun addToGalleryAsShell(context: Context, name: String): Uri {
        val source = File(context.getExternalFilesDir(null), name).also { file -> file.outputStream().use(::writePicture) }
        val target = "/sdcard/Pictures/$name"
        shell("cp ${source.absolutePath} $target")
        source.delete()
        shell("am broadcast -a android.intent.action.MEDIA_SCANNER_SCAN_FILE -d file://$target")
        val deadline = SystemClock.uptimeMillis() + 10_000
        while (true) {
            context.contentResolver.query(MediaStore.Images.Media.EXTERNAL_CONTENT_URI, arrayOf(MediaStore.MediaColumns._ID),
                "${MediaStore.MediaColumns.DISPLAY_NAME} = ?", arrayOf(name), null)?.use {
                if (it.moveToFirst()) return ContentUris.withAppendedId(MediaStore.Images.Media.EXTERNAL_CONTENT_URI, it.getLong(0))
            }
            check(SystemClock.uptimeMillis() < deadline) { "The media scanner did not list $target" }
            SystemClock.sleep(100)
        }
    }

    private fun shell(command: String) {
        ParcelFileDescriptor.AutoCloseInputStream(InstrumentationRegistry.getInstrumentation().uiAutomation.executeShellCommand(command))
            .use { it.readBytes() }
    }
}
