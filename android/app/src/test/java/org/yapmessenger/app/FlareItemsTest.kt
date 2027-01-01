package org.yapmessenger.app

import org.junit.Assert.*
import org.junit.Test

class FlareItemsTest {
    private fun one(size: Float = 0.2f, ratio: Float = 1f, turn: Float = 0f) = FlareItem(1, emoji = "😀", size = size, ratio = ratio, turn = turn)

    @Test fun aNewItemLandsInTheMiddleOnTopAndTenIsTheMost() {
        var items = emptyList<FlareItem>()
        repeat(12) { items = FlareItems.add(items, emoji = "😀") }
        assertEquals(FlareItems.MAX, items.size)
        assertEquals((1..10).toList(), items.map { it.id })
        assertEquals(0.5f, items.last().x, 0f)
        assertEquals(0.5f, items.last().y, 0f)
        assertEquals(FlareItems.EMOJI_SIZE, items.last().size, 0f)
        assertEquals("a new one never takes an id still in use", 11, FlareItems.add(items.drop(1), emoji = "🎉").last().id)
        assertSame(items, FlareItems.add(items, emoji = "🎉"))
        assertTrue("nothing to add", FlareItems.add(emptyList()).isEmpty())
    }

    @Test fun anItemsMiddleStaysOnThePictureAndItsSizeWithinBounds() {
        val moved = FlareItems.moved(one(), 7f, -7f)
        assertEquals(1f, moved.x, 0f)
        assertEquals(0f, moved.y, 0f)
        assertEquals(FlareItems.LARGEST, FlareItems.resized(one(), 100f).size, 0f)
        assertEquals(FlareItems.SMALLEST, FlareItems.resized(one(), 0.001f).size, 0f)
        assertEquals(350f, FlareItems.turned(one(), -10f).turn, 0.001f)
        assertEquals(5f, FlareItems.turned(one(turn = 355f), 10f).turn, 0.001f)
    }

    @Test fun anItemIsTheSameShareOfThePictureAtEverySize() {
        val wide = one(size = 0.4f, ratio = 2f)
        assertEquals(144f to 72f, FlareItems.extent(wide, 360f, 640f))
        assertEquals("twice the picture, twice the item", 288f to 144f, FlareItems.extent(wide, 720f, 1280f))
        assertEquals("a sideways picture goes by its shorter side", 144f to 72f, FlareItems.extent(wide, 640f, 360f))
        assertEquals(36f to 144f, FlareItems.extent(one(size = 0.4f, ratio = 0.25f), 360f, 640f))
    }

    @Test fun aTouchTakesTheTopmostItemAndASmallOneStillHasFortyEightToTouch() {
        val under = one().copy(id = 1)
        val over = one().copy(id = 2)
        assertEquals(2, FlareItems.at(listOf(under, over), 180f, 320f, 360f, 640f, 48f)!!.id)
        assertEquals(listOf(2, 1), FlareItems.front(listOf(under, over), 1).map { it.id })
        val tiny = listOf(one(size = FlareItems.SMALLEST, ratio = 10f))
        assertNotNull("thinner than a finger", FlareItems.at(tiny, 180f, 320f + 23f, 360f, 640f, 48f))
        assertNull(FlareItems.at(tiny, 180f, 320f + 25f, 360f, 640f, 48f))
    }

    @Test fun aTurnedItemIsTouchedWhereItIsDrawn() {
        val strip = listOf(one(size = 0.8f, ratio = 8f, turn = 90f))
        assertNotNull("turned upright", FlareItems.at(strip, 180f, 320f + 130f, 360f, 640f, 48f))
        assertNull(FlareItems.at(strip, 180f + 130f, 320f, 360f, 640f, 48f))
    }

    @Test fun theBinIsAtTheBottomMiddle() {
        assertTrue(FlareItems.overBin(180f, 640f - 44f, 360f, 640f, 1f))
        assertTrue(FlareItems.overBin(360f, 1192f, 720f, 1280f, 2f))
        assertTrue("on down into the strip", FlareItems.overBin(180f, 700f, 360f, 640f, 1f))
        assertFalse(FlareItems.overBin(180f, 520f, 360f, 640f, 1f))
        assertFalse(FlareItems.overBin(40f, 600f, 360f, 640f, 1f))
    }
}
