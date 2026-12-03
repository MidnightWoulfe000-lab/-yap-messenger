package org.yapmessenger.app

import org.junit.Assert.*
import org.junit.Test

class AttachSheetLogicTest {
    private val images = "android.permission.READ_MEDIA_IMAGES"
    private val video = "android.permission.READ_MEDIA_VIDEO"
    private val selected = "android.permission.READ_MEDIA_VISUAL_USER_SELECTED"
    private val storage = "android.permission.READ_EXTERNAL_STORAGE"

    @Test fun theRightPermissionsAreAskedForOnEachAndroidVersion() {
        assertArrayEquals(arrayOf(images, video, selected), mediaPermissions(34))
        assertArrayEquals(arrayOf(images, video, selected), mediaPermissions(35))
        assertArrayEquals(arrayOf(images, video), mediaPermissions(33))
        assertArrayEquals(arrayOf(storage), mediaPermissions(32))
        assertArrayEquals(arrayOf(storage), mediaPermissions(26))
    }

    @Test fun accessIsFullPartialOrNoneFromWhatWasGranted() {
        assertEquals(MediaAccess.Full, mediaAccessFrom(35, setOf(images, video, selected)))
        assertEquals(MediaAccess.Full, mediaAccessFrom(33, setOf(images, video)))
        assertEquals(MediaAccess.Full, mediaAccessFrom(30, setOf(storage)))
        assertEquals("only some photos on Android 14", MediaAccess.Partial, mediaAccessFrom(34, setOf(selected)))
        assertEquals("only photos, not videos", MediaAccess.Partial, mediaAccessFrom(33, setOf(images)))
        assertEquals(MediaAccess.None, mediaAccessFrom(34, emptySet()))
        assertEquals(MediaAccess.None, mediaAccessFrom(30, emptySet()))
        assertEquals("the Android 14 permission means nothing before Android 14", MediaAccess.None, mediaAccessFrom(33, setOf(selected)))
        assertEquals("old storage permission means nothing on Android 13", MediaAccess.None, mediaAccessFrom(33, setOf(storage)))
    }

    @Test fun aSelectionGrowsShrinksAndStopsAtTheLimit() {
        assertEquals(listOf("a"), toggledSelection(emptyList(), "a"))
        assertEquals(listOf("a", "b"), toggledSelection(listOf("a"), "b"))
        assertEquals(listOf("b"), toggledSelection(listOf("a", "b"), "a"))
        val full = (1..MaxPickedMedia).map { "p$it" }
        assertEquals("a new one is refused at the limit", full, toggledSelection(full, "extra"))
        assertEquals("but one can still be taken away", full.drop(1), toggledSelection(full, "p1"))
    }
}
