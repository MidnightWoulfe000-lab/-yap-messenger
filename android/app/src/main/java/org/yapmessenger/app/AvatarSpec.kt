package org.yapmessenger.app

import kotlin.random.Random

/**
 * What a person built in the avatar maker. Every field is an index into the matching list in
 * [AvatarCategory], so the whole thing is twelve small numbers. The option lists and the
 * combination rules follow docs/mockups/avatars-v2/mockup.html, which the drawing in AvatarArt.kt
 * is ported from.
 */
internal data class AvatarSpec(
    val face: Int = 0,
    val skin: Int = 2,
    val hair: Int = 0,
    val hairColour: Int = 1,
    val beard: Int = 0,
    val glasses: Int = 0,
    val headwear: Int = 0,
    val extra: Int = 0,
    val clothes: Int = 0,
    val eyes: Int = 0,
    val mouth: Int = 0,
    /** Index into [AvatarColours]: the background tint and the colour of clothes and trims. */
    val accent: Int = 0
) {
    /** The compact, versioned string stored on this phone and used to tell whether friends need a new picture. */
    fun encode(): String =
        AvatarVersion + ":" + AvatarCategory.entries.joinToString(".") { it.read(this).toString() }

    /** The same avatar with every field forced into range. */
    fun sanitised(): AvatarSpec = AvatarCategory.entries.fold(this) { spec, c ->
        val v = c.read(spec)
        if (v in 0 until c.options.size) spec else c.write(spec, c.default)
    }

    companion object {
        /** Reads [encode]'s output. Null when this is not an avatar string; bad or missing numbers fall back to the defaults. */
        fun decode(text: String?): AvatarSpec? {
            if (text == null || !text.startsWith("$AvatarVersion:")) return null
            val parts = text.substring(AvatarVersion.length + 1).split('.')
            return AvatarCategory.entries.foldIndexed(AvatarSpec()) { i, spec, c ->
                val v = parts.getOrNull(i)?.toIntOrNull()
                if (v != null && v in 0 until c.options.size) c.write(spec, v) else spec
            }
        }
    }
}

private const val AvatarVersion = "a1"

/** The pickers in the maker, in the order of the chips. */
internal enum class AvatarCategory(
    val label: String,
    /** What the option is called in the grid and to a screen reader. */
    val options: List<String>,
    val default: Int,
    val read: (AvatarSpec) -> Int,
    val write: (AvatarSpec, Int) -> AvatarSpec,
    /** The order options are shown in the grid, as option numbers. The numbers themselves never change, so saved avatars keep their look. */
    val displayOrder: List<Int> = options.indices.toList()
) {
    Face("Face", listOf("Round", "Oval", "Square", "Heart"), 0, { it.face }, { s, v -> s.copy(face = v) }),
    Skin("Skin", listOf("Light", "Fair", "Tan", "Brown", "Deep", "Rich"), 2, { it.skin }, { s, v -> s.copy(skin = v) }),
    Hair(
        "Hair",
        listOf(
            "Big curls", "Afro puff", "Short afro", "Long straight", "Wavy", "Bob with fringe", "High bun", "Two braids",
            "Locs", "Pixie", "Buzz cut", "Side-part short", "Quiff", "Messy spikes", "Bald",
            // Added later: new numbers, so every avatar saved before keeps its hairstyle.
            "Crew cut", "Fade", "High-top fade", "Undercut", "Slicked back", "Man bun", "Curly top", "Cornrows", "Waves", "Mohawk"
        ),
        0, { it.hair }, { s, v -> s.copy(hair = v) },
        displayOrder = HairDisplayOrder
    ),
    HairColour(
        "Hair colour", listOf("Black", "Dark brown", "Brown", "Auburn", "Blonde", "Grey", "Accent"), 1,
        { it.hairColour }, { s, v -> s.copy(hairColour = v) }
    ),
    Beard("Beard", listOf("None", "Stubble", "Short beard", "Full beard", "Moustache"), 0, { it.beard }, { s, v -> s.copy(beard = v) }),
    Glasses("Glasses", listOf("None", "Round", "Square", "Sunglasses"), 0, { it.glasses }, { s, v -> s.copy(glasses = v) }),
    Headwear(
        "Headwear",
        listOf("None", "Hijab", "Turban", "Beret", "Cap forwards", "Cap backwards", "Beanie", "Bucket hat"),
        0, { it.headwear }, { s, v -> s.copy(headwear = v) }
    ),
    Extras("Extras", listOf("None", "Hoops", "Studs", "Headphones", "Freckles", "Nose ring"), 0, { it.extra }, { s, v -> s.copy(extra = v) }),
    Clothes(
        "Clothes", listOf("Tee", "Hoodie", "Collared shirt", "Polka-dot top", "Jumper", "Scarf"), 0,
        { it.clothes }, { s, v -> s.copy(clothes = v) }
    ),
    Eyes("Eyes", listOf("Dots", "Happy", "Lashes"), 0, { it.eyes }, { s, v -> s.copy(eyes = v) }),
    Mouth("Mouth", listOf("Open smile", "Small smile", "Wide smile"), 0, { it.mouth }, { s, v -> s.copy(mouth = v) }),
    Colour("Colour", listOf("Lime", "Blue", "Coral", "Teal", "Violet", "Amber"), 0, { it.accent }, { s, v -> s.copy(accent = v) });

    fun name(spec: AvatarSpec): String = options.getOrElse(read(spec)) { options[default] }
}

/** Hair grid order, by option number: Buzz cut, Crew cut, Fade, Waves, Side-part short, Quiff, Slicked back, Undercut, High-top fade, Curly top, Messy spikes, Mohawk, Cornrows, Man bun, Pixie, Short afro, Afro puff, Big curls, Bob with fringe, Wavy, Long straight, High bun, Two braids, Locs, Bald. */
internal val HairDisplayOrder: List<Int> = listOf(10, 15, 16, 23, 11, 12, 19, 18, 17, 21, 13, 24, 22, 20, 9, 2, 1, 0, 5, 4, 3, 6, 7, 8, 14)

// Named option numbers the rules and the drawing refer to.
internal const val HairBald = 14
internal const val HairColourAccent = 6
internal const val BeardNone = 0
internal const val BeardStubble = 1
internal const val BeardShort = 2
internal const val BeardFull = 3
internal const val BeardMoustache = 4
internal const val HeadNone = 0
internal const val HeadHijab = 1
internal const val HeadTurban = 2
internal const val ExtraHoops = 1
internal const val ExtraStuds = 2
internal const val ExtraHeadphones = 3
internal const val ExtraFreckles = 4
internal const val ExtraNoseRing = 5

/** Headwear that sits on the hair (beret, caps, beanie, bucket hat): these swap tall hair for a low version. */
internal fun isHat(headwear: Int): Boolean = headwear >= 3

/**
 * Picks one option, keeping the combination sensible. A hijab or turban hides hair, so choosing a
 * hairstyle (other than bald) or a hair colour while one is on takes it off; a hijab also hides a
 * beard, so choosing a beard takes the hijab off. A beard stays under a turban.
 */
internal fun AvatarSpec.with(category: AvatarCategory, value: Int): AvatarSpec {
    val picked = category.write(this, value.coerceIn(0, category.options.size - 1))
    val coveringHair = picked.headwear == HeadHijab || picked.headwear == HeadTurban
    val changesHair = (category == AvatarCategory.Hair && value != HairBald) || category == AvatarCategory.HairColour
    return when {
        changesHair && coveringHair && picked.hair != HairBald -> picked.copy(headwear = HeadNone)
        category == AvatarCategory.Beard && value != BeardNone && picked.headwear == HeadHijab -> picked.copy(headwear = HeadNone)
        else -> picked
    }
}

/** What is drawn for a given avatar: the rules in one place, so the drawing and the tests agree. */
internal data class AvatarLayerPlan(
    val showHair: Boolean,
    /** Use the low hair that fits under a hat. */
    val lowHair: Boolean,
    /** False under a hijab: no neck, collar, ears or earrings. */
    val showNeckAndEars: Boolean,
    val showBeard: Boolean,
    val showEarrings: Boolean,
    val showHeadwear: Boolean
)

internal fun AvatarSpec.plan(): AvatarLayerPlan {
    val hijab = headwear == HeadHijab
    return AvatarLayerPlan(
        showHair = headwear != HeadHijab && headwear != HeadTurban,
        lowHair = isHat(headwear),
        showNeckAndEars = !hijab,
        showBeard = beard != BeardNone && !hijab,
        showEarrings = !hijab && (extra == ExtraHoops || extra == ExtraStuds),
        showHeadwear = headwear != HeadNone
    )
}

/** A random avatar for the shuffle button; the same rules apply, and the accent is kept unless [keepAccent] is false. */
internal fun AvatarSpec.shuffled(random: Random = Random, keepAccent: Boolean = false): AvatarSpec {
    var next = this
    for (c in AvatarCategory.entries) {
        if (c == AvatarCategory.Headwear && random.nextBoolean()) {
            next = next.copy(headwear = HeadNone)
            continue
        }
        if (c == AvatarCategory.Colour && keepAccent) continue
        next = c.write(next, random.nextInt(c.options.size))
    }
    if (next.headwear == HeadHijab || next.headwear == HeadTurban) {
        next = next.copy(hair = HairBald, beard = if (next.headwear == HeadHijab) BeardNone else next.beard)
    }
    return next
}

/**
 * What the maker opens with: the saved avatar as it was saved, or, for someone with none, a random
 * one from the shuffle (so nobody starts as one particular person), in their profile [accent].
 */
internal fun startingAvatar(saved: AvatarSpec?, accent: Int, random: Random = Random): AvatarSpec =
    saved ?: AvatarSpec(accent = accent).shuffled(random, keepAccent = true).sanitised()

/** "Round face, Tan skin, Big curls hair, ..." for screen readers; only options that matter are named. */
internal fun AvatarSpec.describe(): String {
    val parts = mutableListOf("${AvatarCategory.Face.name(this)} face", "${AvatarCategory.Skin.name(this)} skin")
    parts += if (hair == HairBald) "Bald" else "${AvatarCategory.Hair.name(this)} hair, ${AvatarCategory.HairColour.name(this)}"
    if (beard != BeardNone) parts += AvatarCategory.Beard.name(this)
    if (glasses != 0) parts += "${AvatarCategory.Glasses.name(this)} glasses".replace("Sunglasses glasses", "Sunglasses")
    if (headwear != HeadNone) parts += AvatarCategory.Headwear.name(this)
    if (extra != 0) parts += AvatarCategory.Extras.name(this)
    parts += AvatarCategory.Clothes.name(this)
    parts += "${AvatarCategory.Colour.name(this)} accent"
    return "Your avatar: " + parts.joinToString(", ")
}

/** Sample people for previews: a varied mix, like the fifteen in the mockup. */
internal val SampleAvatars = listOf(
    AvatarSpec(face = 0, skin = 2, hair = 14, hairColour = 0, headwear = HeadHijab, clothes = 4, eyes = 2, accent = 3),
    AvatarSpec(face = 1, skin = 0, hair = 6, hairColour = 5, glasses = 1, clothes = 2, eyes = 1, mouth = 1, accent = 4),
    AvatarSpec(face = 3, skin = 5, hair = 1, hairColour = 0, extra = ExtraHeadphones, clothes = 1, eyes = 1, accent = 0),
    AvatarSpec(face = 2, skin = 3, hair = 11, hairColour = 0, beard = BeardFull, glasses = 2, headwear = 6, clothes = 0, accent = 1),
    AvatarSpec(face = 0, skin = 0, hair = 4, hairColour = 3, extra = ExtraFreckles, clothes = 0, eyes = 2, accent = 2),
    AvatarSpec(face = 3, skin = 4, hair = 7, hairColour = 0, extra = ExtraHoops, clothes = 3, eyes = 2, accent = 5),
    AvatarSpec(face = 2, skin = 2, hair = HairBald, hairColour = 0, beard = BeardFull, headwear = HeadTurban, clothes = 4, mouth = 1, accent = 1),
    AvatarSpec(face = 1, skin = 5, hair = 8, hairColour = 1, glasses = 3, clothes = 1, mouth = 2, accent = 4),
    AvatarSpec(face = 1, skin = 1, hair = 3, hairColour = 0, headwear = 7, extra = ExtraNoseRing, eyes = 1, clothes = 0, accent = 0),
    AvatarSpec(face = 2, skin = 1, hair = 13, hairColour = 4, beard = BeardStubble, headwear = 5, clothes = 1, mouth = 2, accent = 3),
    AvatarSpec(face = 3, skin = 0, hair = 5, hairColour = 4, headwear = 3, extra = ExtraStuds, clothes = 5, eyes = 2, mouth = 1, accent = 2),
    AvatarSpec(face = 0, skin = 3, hair = 10, hairColour = 1, extra = ExtraHoops, clothes = 3, eyes = 1, accent = 5),
    AvatarSpec(face = 0, skin = 4, hair = 0, hairColour = 1, extra = ExtraStuds, clothes = 4, eyes = 2, accent = 1),
    AvatarSpec(face = 1, skin = 1, hair = 12, hairColour = 2, beard = BeardMoustache, clothes = 2, mouth = 2, accent = 3),
    AvatarSpec(face = 2, skin = 4, hair = 2, hairColour = 0, beard = BeardShort, headwear = 4, clothes = 0, accent = 0)
)
