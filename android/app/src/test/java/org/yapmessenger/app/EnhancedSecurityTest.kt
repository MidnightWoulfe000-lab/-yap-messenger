package org.yapmessenger.app

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import org.yapmessenger.app.SecurityOption.AppLock
import org.yapmessenger.app.SecurityOption.DirectTor
import org.yapmessenger.app.SecurityOption.FlareOff
import org.yapmessenger.app.SecurityOption.HideNames
import org.yapmessenger.app.SecurityOption.HideText

class EnhancedSecurityTest {
    /** A phone: where each option stands, what can be changed, and what is kept on it. */
    private class Phone(vararg private: SecurityOption, var available: Set<SecurityOption> = SecurityOption.entries.toSet()) {
        val on = private.toMutableSet()
        var stored = emptySet<String>()
        // A new memory on every use, as after a restart.
        val memory get() = EnhancedSecurityMemory({ stored }) { stored = it }
        val state get() = SecurityState(on.toSet(), available)
        val masterOn get() = EnhancedSecurityRules.masterOn(state)
        val count get() = EnhancedSecurityRules.count(state)

        fun turnMasterOn(refused: Set<SecurityOption> = emptySet()) {
            val kept = EnhancedSecurityRules.rememberedAfterTurnOn(state, memory.remembered())
            on += EnhancedSecurityRules.toTurnOn(state) - refused
            memory.remember(kept)
        }
        fun turnMasterOff() {
            on -= EnhancedSecurityRules.toTurnOff(state, memory.remembered())
            memory.clear()
        }
        fun byHand(option: SecurityOption, private: Boolean) {
            memory.changedByHand(option)
            if (private) on += option else on -= option
        }
    }

    @Test fun theMasterIsDerivedFromEveryAvailableOption() {
        val phone = Phone(HideText)
        assertFalse(phone.masterOn)
        assertEquals(1, phone.count)
        SecurityOption.entries.forEach { phone.byHand(it, true) }
        assertTrue(phone.masterOn)
        phone.byHand(DirectTor, false)
        assertFalse(phone.masterOn)
        assertEquals(4, phone.count)
    }

    @Test fun onSetsEverythingAndOffPutsBackWhatWasThereBefore() {
        val phone = Phone(HideNames) // names set by hand first; message text shown by hand
        phone.turnMasterOn()
        assertTrue(phone.masterOn)
        phone.turnMasterOff()
        assertEquals(setOf(HideNames), phone.on)
        assertEquals(emptySet<String>(), phone.stored)
    }

    @Test fun anOptionChangedByHandAfterwardsKeepsTheValueItWasGiven() {
        val phone = Phone()
        phone.turnMasterOn()
        phone.byHand(AppLock, false)
        phone.byHand(AppLock, true)
        phone.byHand(HideText, false)
        phone.turnMasterOn()
        phone.turnMasterOff()
        // App lock was set by hand, so it stays on. Message text was shown by hand before the second press, so it is shown again.
        assertEquals(setOf(AppLock), phone.on)
    }

    @Test fun setOneByOneThenOffReturnsEachOptionToTheDefault() {
        val phone = Phone()
        SecurityOption.entries.forEach { phone.byHand(it, true) }
        phone.turnMasterOff()
        assertEquals("message text stays hidden: that is the default", setOf(HideText), phone.on)
    }

    @Test fun changingEveryOptionByHandLeavesNothingRememberedSoOffStillWorks() {
        val phone = Phone()
        phone.turnMasterOn()
        SecurityOption.entries.forEach { phone.byHand(it, false); phone.byHand(it, true) }
        phone.turnMasterOff()
        assertFalse(phone.masterOn)
        assertEquals(setOf(HideText), phone.on)
    }

    @Test fun anUnavailableOptionIsNeitherCountedNorChanged() {
        val phone = Phone(HideText, available = SecurityOption.entries.toSet() - AppLock)
        phone.turnMasterOn()
        assertTrue(phone.masterOn)
        assertEquals(4, phone.count)
        assertFalse(AppLock in phone.on)
        assertFalse("AppLock" in phone.stored)
    }

    @Test fun aRefusedOptionLeavesTheMasterOffAndTheRestOn() {
        val phone = Phone(HideText)
        phone.turnMasterOn(refused = setOf(AppLock))
        assertFalse(phone.masterOn)
        assertEquals(4, phone.count)
        phone.turnMasterOn()
        phone.turnMasterOff()
        assertEquals(setOf(HideText), phone.on)
    }

    @Test fun anOptionThatBecameUnavailableDoesNotLeaveTheMasterStuckOn() {
        val phone = Phone(HideNames, DirectTor, FlareOff, HideText)
        phone.turnMasterOn() // only app lock changes
        phone.available -= AppLock
        assertTrue(phone.masterOn)
        phone.turnMasterOff()
        assertFalse(phone.masterOn)
    }

    @Test fun whatTheMasterChangedSurvivesARestartAndUnknownNamesAreIgnored() {
        var stored = setOf("DirectTor", "SomethingOld")
        val memory = EnhancedSecurityMemory({ stored }) { stored = it }
        assertEquals(setOf(DirectTor), memory.remembered())
        memory.changedByHand(DirectTor)
        assertEquals(emptySet<SecurityOption>(), memory.remembered())
    }
}
