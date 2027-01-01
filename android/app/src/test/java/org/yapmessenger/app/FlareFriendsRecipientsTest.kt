package org.yapmessenger.app

import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Test

class FlareFriendsRecipientsTest {
    @Test
    fun everyFriendLeavesTheKeyOut() {
        assertNull(FlareFriendsRecipients.refusal(null))
        assertFalse(FlareFriendsRecipients.put(JSONObject(), null).has("to"))
    }

    @Test
    fun chosenFriendsArePassedOn() {
        assertNull(FlareFriendsRecipients.refusal(listOf("aa11")))
        val to = FlareFriendsRecipients.put(JSONObject(), listOf("aa11", "bb22")).getJSONArray("to")
        assertEquals(listOf("aa11", "bb22"), (0 until to.length()).map { to.getString(it) })
    }

    @Test
    fun anEmptyListIsRefusedAndNeverMeansEveryFriend() {
        assertEquals("Choose at least one friend.", FlareFriendsRecipients.refusal(emptyList()))
        assertEquals(0, FlareFriendsRecipients.put(JSONObject(), emptyList()).getJSONArray("to").length())
    }
}
