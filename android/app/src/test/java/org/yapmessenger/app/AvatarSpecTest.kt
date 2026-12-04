package org.yapmessenger.app

import kotlin.random.Random
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** The avatar maker's data: its string form, the combination rules and the shuffle. */
class AvatarSpecTest {
    private val busy = AvatarSpec(face = 3, skin = 5, hair = 8, hairColour = 6, beard = 3, glasses = 3, headwear = 7, extra = 5, clothes = 5, eyes = 2, mouth = 2, accent = 4)

    @Test fun everySampleSurvivesEncodingAndDecoding() {
        for (spec in SampleAvatars + busy + AvatarSpec()) assertEquals(spec, AvatarSpec.decode(spec.encode()))
    }

    @Test fun theStringIsVersionedAndCompact() {
        assertEquals("a1:0.2.0.1.0.0.0.0.0.0.0.0", AvatarSpec().encode())
        assertTrue(busy.encode().startsWith("a1:"))
        assertTrue(busy.encode().length < 40)
    }

    @Test fun notAnAvatarStringIsNull() {
        assertNull(AvatarSpec.decode(null))
        assertNull(AvatarSpec.decode(""))
        assertNull(AvatarSpec.decode("garbage"))
        assertNull(AvatarSpec.decode("a2:0.0.0"))
        assertNull(AvatarSpec.decode("1:0.0.0"))
    }

    @Test fun badOrOutOfRangeNumbersFallBackToTheDefaults() {
        val defaults = AvatarSpec()
        assertEquals(defaults, AvatarSpec.decode("a1:"))
        assertEquals(defaults, AvatarSpec.decode("a1:x.y.z"))
        assertEquals(defaults, AvatarSpec.decode("a1:99.-1.99.99.99.99.99.99.99.99.99.99"))
        // Only the bad field falls back: the good ones around it are kept.
        val partly = AvatarSpec.decode("a1:1.99.3.x.2.1.0.0.0.0.0.5")!!
        assertEquals(AvatarSpec(face = 1, hair = 3, beard = 2, glasses = 1, accent = 5), partly)
        // Missing and extra fields are tolerated.
        assertEquals(AvatarSpec(face = 2), AvatarSpec.decode("a1:2"))
        assertEquals(AvatarSpec(face = 2), AvatarSpec.decode("a1:2.2.0.1.0.0.0.0.0.0.0.0.7.7.7"))
    }

    @Test fun sanitisingForcesEveryFieldIntoRange() {
        val wild = AvatarSpec(face = 40, skin = -3, hair = 99, accent = 12)
        assertEquals(AvatarSpec(), wild.sanitised())
        assertEquals(busy, busy.sanitised())
    }

    @Test fun everyCategoryReadsAndWritesItsOwnField() {
        for (c in AvatarCategory.entries) {
            val last = c.options.size - 1
            assertEquals(last, c.read(c.write(AvatarSpec(), last)))
            assertTrue("${c.label} default is in range", c.default in 0..last)
        }
        assertEquals(12, AvatarCategory.entries.size)
        assertEquals(15, AvatarCategory.Hair.options.size)
        assertEquals("Bald", AvatarCategory.Hair.options[HairBald])
    }

    @Test fun aHijabHidesHairNeckEarsEarringsAndBeard() {
        val plan = busy.copy(headwear = HeadHijab, extra = ExtraHoops).plan()
        assertFalse(plan.showHair)
        assertFalse(plan.showNeckAndEars)
        assertFalse(plan.showBeard)
        assertFalse(plan.showEarrings)
        assertTrue(plan.showHeadwear)
    }

    @Test fun aTurbanHidesHairButKeepsTheBeardNeckAndEars() {
        val plan = busy.copy(headwear = HeadTurban, extra = ExtraStuds).plan()
        assertFalse(plan.showHair)
        assertTrue(plan.showBeard)
        assertTrue(plan.showNeckAndEars)
        assertTrue(plan.showEarrings)
    }

    @Test fun hatsUseTheLowHairAndOtherHeadwearDoesNot() {
        for (hat in 3..7) {
            val plan = AvatarSpec(headwear = hat).plan()
            assertTrue("headwear $hat shows low hair", plan.lowHair)
            assertTrue(plan.showHair)
        }
        for (other in listOf(HeadNone, HeadHijab, HeadTurban)) assertFalse(AvatarSpec(headwear = other).plan().lowHair)
        assertFalse(AvatarSpec().plan().lowHair)
        assertTrue(AvatarSpec().plan().showHair)
    }

    @Test fun pickingAHairstyleRemovesAHijabOrTurban() {
        for (cover in listOf(HeadHijab, HeadTurban)) {
            val covered = AvatarSpec(hair = HairBald, headwear = cover)
            assertEquals(HeadNone, covered.with(AvatarCategory.Hair, 3).headwear)
            assertEquals(3, covered.with(AvatarCategory.Hair, 3).hair)
        }
    }

    @Test fun pickingBaldKeepsTheCovering() {
        val covered = AvatarSpec(hair = 3, headwear = HeadTurban)
        assertEquals(HeadTurban, covered.with(AvatarCategory.Hair, HairBald).headwear)
    }

    @Test fun pickingABeardRemovesAHijabButNotATurban() {
        assertEquals(HeadNone, AvatarSpec(hair = HairBald, headwear = HeadHijab).with(AvatarCategory.Beard, BeardFull).headwear)
        assertEquals(HeadTurban, AvatarSpec(hair = HairBald, headwear = HeadTurban).with(AvatarCategory.Beard, BeardFull).headwear)
        // Choosing no beard leaves the hijab alone.
        assertEquals(HeadHijab, AvatarSpec(hair = HairBald, headwear = HeadHijab).with(AvatarCategory.Beard, BeardNone).headwear)
    }

    @Test fun pickingAHatLeavesHairAndBeardAlone() {
        val picked = busy.copy(headwear = HeadNone).with(AvatarCategory.Headwear, 6)
        assertEquals(6, picked.headwear)
        assertEquals(busy.hair, picked.hair)
        assertEquals(busy.beard, picked.beard)
    }

    @Test fun otherChoicesJustChangeThatField() {
        val spec = AvatarSpec()
        assertEquals(spec.copy(skin = 4), spec.with(AvatarCategory.Skin, 4))
        assertEquals(spec.copy(accent = 5), spec.with(AvatarCategory.Colour, 5))
        // An out-of-range pick is held to the last option instead of breaking the avatar.
        assertEquals(spec.copy(mouth = 2), spec.with(AvatarCategory.Mouth, 40))
    }

    @Test fun everyShuffleIsValidAndFollowsTheRules() {
        val random = Random(42)
        repeat(300) {
            val s = AvatarSpec().shuffled(random)
            assertEquals(s, s.sanitised())
            if (s.headwear == HeadHijab || s.headwear == HeadTurban) assertEquals(HairBald, s.hair)
            if (s.headwear == HeadHijab) assertEquals(BeardNone, s.beard)
        }
    }

    @Test fun shufflingCanKeepTheAccent() {
        val random = Random(7)
        repeat(50) { assertEquals(3, AvatarSpec(accent = 3).shuffled(random, keepAccent = true).accent) }
    }

    @Test fun theDescriptionChangesWithTheChoices() {
        val a = AvatarSpec().describe()
        assertTrue(a.startsWith("Your avatar:"))
        assertNotEquals(a, AvatarSpec(hair = 12).describe())
        assertTrue(AvatarSpec(hair = 12).describe().contains("Quiff"))
        assertTrue(AvatarSpec(glasses = 3).describe().contains("Sunglasses"))
        assertFalse(AvatarSpec(glasses = 3).describe().contains("Sunglasses glasses"))
    }
}
