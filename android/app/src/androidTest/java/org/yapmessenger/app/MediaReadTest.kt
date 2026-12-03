package org.yapmessenger.app

import android.content.ContentValues
import android.provider.MediaStore
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith

/** The grid's real source: the phone's own gallery, read with the permission the manifest now declares. */
@RunWith(AndroidJUnit4::class)
class MediaReadTest {
    @Test fun theLatestPhotoInTheGalleryIsFoundOnceAccessIsGranted() {
        val context = InstrumentationRegistry.getInstrumentation().targetContext
        // Granted for the rest of the run: the other tests give the sheet their own answers, so none of them depends on this.
        mediaPermissions().forEach { InstrumentationRegistry.getInstrumentation().uiAutomation.grantRuntimePermission(context.packageName, it) }
        val values = ContentValues().apply {
            put(MediaStore.Images.Media.DISPLAY_NAME, "yap-grid-test-${System.nanoTime()}.png")
            put(MediaStore.Images.Media.MIME_TYPE, "image/png")
            put(MediaStore.Images.Media.RELATIVE_PATH, "Pictures/YapTest")
        }
        val uri = context.contentResolver.insert(MediaStore.Images.Media.EXTERNAL_CONTENT_URI, values)!!
        try {
            context.contentResolver.openOutputStream(uri)!!.use {
                android.graphics.Bitmap.createBitmap(16, 16, android.graphics.Bitmap.Config.ARGB_8888).compress(android.graphics.Bitmap.CompressFormat.PNG, 100, it)
            }
            assertTrue("access is granted", mediaAccess(context) != MediaAccess.None)
            val found = loadRecentMedia(context)
            assertTrue("the new picture is in the list", found.any { it.uri == uri })
            assertTrue("newest first", found.zipWithNext().all { (a, b) -> a.addedAt >= b.addedAt })
            assertTrue("a tile can be made from it", loadTile(context, found.first { it.uri == uri }, 128) != null)
        } finally {
            context.contentResolver.delete(uri, null, null)
        }
    }
}
