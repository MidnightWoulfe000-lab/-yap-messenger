package org.yapmessenger.app

import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.RoundRect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Matrix
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.PathFillType
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.clipPath
import androidx.compose.ui.graphics.drawscope.withTransform
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.graphics.vector.PathParser

/*
 * The avatar maker's drawing. Every shape is ported from docs/mockups/avatars-v2/mockup.html, which
 * stays the source of truth: the same 200 x 200 view box, path data, fills, round-capped strokes and
 * layer order. Paths are parsed once and kept, so drawing an avatar is only a few dozen draw calls.
 */

private val AvInk = Color(0xFF1B1F4B)
private val AvLightLine = Color(0xFF5560A8)
/** Outline on the two deepest skin tones, where the ink outline would be too faint. */
private val AvLiftedInk = Color(0xFF4A4F9A)
private val AvPaper = Color.White
private const val SW = 5f

private class AvSkin(val fill: Color, val freckle: Color)

private val Skins = listOf(
    AvSkin(Color(0xFFFFE3CF), Color(0xFFD98862)), AvSkin(Color(0xFFF6C9A5), Color(0xFFCF8A5E)), AvSkin(Color(0xFFE3A877), Color(0xFFB06A3E)),
    AvSkin(Color(0xFFBF8052), Color(0xFF8B4F2A)), AvSkin(Color(0xFF8C5636), Color(0xFFBB7E58)), AvSkin(Color(0xFF613925), Color(0xFF8F6046))
)

/** AvHair colour: [fill] is the hair, [shine] the strands drawn on it, [accent] the person's accent colour for ties and clips. */
private class AvHair(val fill: Color, val shine: Color, val accent: Color)

private val HairFills = listOf(
    AvInk to Color(0xFF7077C4), Color(0xFF4A2F2A) to Color(0xFF9A7064), Color(0xFF8A5A3A) to AvInk,
    Color(0xFFB8502B) to AvInk, Color(0xFFF2CB6B) to AvInk, Color(0xFFD9DCE6) to AvInk
)

/** A beard in solid ink swallowed the face, so black hair gets a slightly lifted shade for beards. */
private fun beardColour(c: Color): Color = if (c == AvInk) Color(0xFF2C3270) else c

// ---- Path building and caching ----

private val parser = PathParser()
private val parsed = java.util.concurrent.ConcurrentHashMap<String, Path>()

/** An SVG path, parsed once. */
private fun p(d: String): Path = parsed.getOrPut(d) { synchronized(parser) { parser.clear(); parser.parsePathString(d).toPath() } }

private fun evenOdd(d: String): Path = Path().apply { addPath(p(d)); fillType = PathFillType.EvenOdd }
private fun circle(x: Float, y: Float, r: Float) = Path().apply { addOval(androidx.compose.ui.geometry.Rect(x - r, y - r, x + r, y + r)) }
private fun ellipse(x: Float, y: Float, rx: Float, ry: Float) = Path().apply { addOval(androidx.compose.ui.geometry.Rect(x - rx, y - ry, x + rx, y + ry)) }
private fun rrect(x: Float, y: Float, w: Float, h: Float, r: Float) = Path().apply { addRoundRect(RoundRect(x, y, x + w, y + h, r, r)) }

private val Mirror = Matrix(
    floatArrayOf(
        -1f, 0f, 0f, 0f,
        0f, 1f, 0f, 0f,
        0f, 0f, 1f, 0f,
        200f, 0f, 0f, 1f
    )
)

private fun mirrored(path: Path): Path = Path().apply { fillType = path.fillType; addPath(path); transform(Mirror) }

/** The shapes plus their mirror image about the middle of the face. */
private fun both(vararg shapes: Path): List<Path> = shapes.toList() + shapes.map { mirrored(it) }
private fun ring(points: List<Pair<Float, Float>>, r: Float): List<Path> = both(*points.map { circle(it.first, it.second, r) }.toTypedArray())

// ---- Drawing helpers, one per helper in the mockup script ----

private fun DrawScope.stroke(path: Path, colour: Color = AvInk, width: Float = 3f) =
    drawPath(path, colour, style = Stroke(width, cap = StrokeCap.Round, join = StrokeJoin.Round))

/** ST: a line or curve. */
private fun DrawScope.st(d: String, colour: Color = AvInk, width: Float = 3f) = stroke(p(d), colour, width)

/** SH: a filled shape with an outline. */
private fun DrawScope.sh(path: Path, fill: Color, width: Float = SW, outline: Color = AvInk) {
    drawPath(path, fill)
    stroke(path, outline, width)
}
private fun DrawScope.sh(d: String, fill: Color, width: Float = SW, outline: Color = AvInk) = sh(p(d), fill, width, outline)

/** F: a fill with no outline, then an outline along only one edge. */
private fun DrawScope.f(fillD: String, fill: Color, edgeD: String) {
    drawPath(p(fillD), fill)
    st(edgeD, AvInk, SW)
}

/** U: shapes outlined as one lump (outline first, then the fill over the joins). */
private fun DrawScope.u(shapes: List<Path>, fill: Color) {
    for (s in shapes) { drawPath(s, AvInk); stroke(s, AvInk, SW * 2) }
    for (s in shapes) drawPath(s, fill)
}
private fun DrawScope.u(d: String, fill: Color) = u(listOf(p(d)), fill)

/** M: runs the drawing a second time, flipped about the middle of the face. */
private inline fun DrawScope.m(block: DrawScope.() -> Unit) {
    block()
    withTransform({ scale(-1f, 1f, Offset(100f, 0f)) }) { block() }
}

private fun DrawScope.dot(x: Float, y: Float, r: Float, fill: Color, outline: Color? = null, width: Float = 0f) {
    drawCircle(fill, r, Offset(x, y))
    if (outline != null) drawCircle(outline, r, Offset(x, y), style = Stroke(width, cap = StrokeCap.Round, join = StrokeJoin.Round))
}

// ---- Faces ----

private class AvFace(val d: String, val earX: Float)

private val Faces = listOf(
    AvFace("M55 90 C55 60 75 38 100 38 C125 38 145 60 145 90 C145 118 126 140 100 140 C74 140 55 118 55 90Z", 56f),
    AvFace("M59 88 C59 58 77 36 100 36 C123 36 141 58 141 88 C141 120 124 144 100 144 C76 144 59 120 59 88Z", 60f),
    AvFace("M56 82 C56 52 76 38 100 38 C124 38 144 52 144 82 L144 110 C144 130 126 140 100 140 C74 140 56 130 56 110Z", 56f),
    AvFace("M54 82 C54 56 74 38 100 38 C126 38 146 56 146 82 C146 110 124 134 100 144 C76 134 54 110 54 82Z", 59f)
)

private const val NeckD = "M84 118 L84 150 C86 164 114 164 116 150 L116 118Z"
private const val BodyD = "M22 200 C22 166 52 152 84 148 L116 148 C148 152 178 166 178 200Z"

private fun DrawScope.eyes(style: Int) {
    val xs = listOf(82f, 118f)
    if (style == 1) {
        for (x in xs) st("M${x - 8} 97 Q$x 85 ${x + 8} 97", AvInk, 4.5f)
        return
    }
    for (x in xs) {
        dot(x, 94f, 4.6f, AvInk)
        dot(x - 1.5f, 92.4f, 1.4f, AvPaper)
    }
    if (style == 2) {
        st("M77 91.5 L72.5 90", AvInk, 3.4f); st("M77.5 94.5 L72.5 95.5", AvInk, 3.4f)
        st("M123 91.5 L127.5 90", AvInk, 3.4f); st("M122.5 94.5 L127.5 95.5", AvInk, 3.4f)
    }
}

private fun DrawScope.mouth(style: Int) {
    when (style) {
        1 -> st("M91 121 Q100 129 109 121", AvInk, 4.5f)
        2 -> st("M84 118 Q100 134 116 118", AvInk, 4.5f)
        else -> sh("M84 118 C87 134 113 134 116 118 Z", AvPaper, 4.5f)
    }
}

// ---- AvHair ----

private val Dome = ellipse(100f, 66f, 52f, 44f)
private val LowTuft = both(p("M56 74 L54 100 L62 106 L67 96 L66 72Z"))
private fun curtain(len: Int) = both(p("M52 72 C42 86 41 ${len - 18} 43 ${len - 6} C45 ${len + 6} 63 ${len + 6} 63 ${len - 6} L68 96Z"))
private val Curtain176 = curtain(176)
private val Curtain160 = curtain(160)
private val Curtain136 = curtain(136)
private val BraidShapes: List<Path> = both(*(0 until 7).map { k -> ellipse(50f + if (k % 2 == 1) 3f else -3f, 102f + k * 11f, 8.5f, 7f) }.toTypedArray())
private val PuffLow = both(circle(50f, 92f, 14f), circle(48f, 110f, 12f))
private val CurlsBack = ring(listOf(50f to 100f, 46f to 80f, 52f to 60f, 66f to 44f, 84f to 33f), 16f) + circle(100f, 29f, 16f) + ellipse(100f, 70f, 50f, 40f)
private val CurlsFront = ring(listOf(66f to 58f, 82f to 46f), 14f) + circle(100f, 42f, 14f) + ring(listOf(56f to 76f), 12f)
private val PuffBack = both(circle(58f, 34f, 22f)) + Dome
private val AfroBack = ring(listOf(50f to 86f, 50f to 66f, 58f to 48f, 72f to 34f, 88f to 27f), 17f) + circle(100f, 25f, 17f) + ellipse(100f, 62f, 50f, 40f)
private val BunBack = listOf(circle(100f, 26f, 18f), Dome)
private val BraidsBack = BraidShapes + Dome
private val LocsBackDome = listOf(Dome)
private val ManBunBack = listOf(circle(100f, 22f, 15f), ellipse(100f, 64f, 50f, 40f))
private val CurlyTopBack = ring(listOf(60f to 54f, 68f to 40f, 82f to 30f), 14f) + circle(100f, 26f, 14f) + ellipse(100f, 56f, 44f, 32f)
private val CurlyTopFront = ring(listOf(64f to 60f, 76f to 50f), 11f) + circle(100f, 46f, 11f) + ring(listOf(88f to 44f), 10f)

/** Shaved or faded sides: the scalp as a soft, see-through cap with fine stubble. */
private const val FadeCapD = "M54 92 C46 52 68 32 100 32 C132 32 154 52 146 92 C142 72 130 60 100 58 C70 60 58 72 54 92Z"
private val FadeDots = listOf(
    58f to 86f, 62f to 78f, 57f to 72f, 64f to 70f, 60f to 62f, 66f to 60f, 62f to 54f, 70f to 52f, 68f to 44f,
    76f to 42f, 74f to 36f, 82f to 36f, 60f to 80f, 66f to 76f, 72f to 48f, 80f to 40f, 58f to 66f, 64f to 52f
)

private fun DrawScope.fadeCap(c: AvHair) {
    drawPath(p(FadeCapD), c.fill.copy(alpha = .5f))
    m { for ((x, y) in FadeDots) drawCircle(c.fill.copy(alpha = .8f), 1.3f, Offset(x, y)) }
}

/** The styles added after the first fifteen (numbers 15 to 24); all of them wear the short tuft under a hat. */
private val NewShortStyles = (15..24).toSet()

/** One separate, rounded loc: an outlined rounded bar from y to [bottom]. */
private fun DrawScope.loc(x: Float, y: Float, w: Float, bottom: Float, fill: Color) {
    val path = rrect(x, y, w, bottom - y, w / 2f)
    sh(path, fill, 4.5f)
}

private val LocBackSpecs = listOf(35f to 150f, 46f to 170f, 57f to 140f)

private fun DrawScope.locsBack(c: AvHair) {
    for ((x, bottom) in LocBackSpecs) m { loc(x, 70f, 11f, bottom, c.fill) }
}

private fun DrawScope.hairBack(style: Int, c: AvHair, low: Boolean) {
    if (low) {
        when (style) {
            0, 1, 2 -> u(PuffLow, c.fill)
            3 -> u(Curtain176, c.fill)
            4 -> u(Curtain160, c.fill)
            5 -> u(Curtain136, c.fill)
            7 -> { u(BraidShapes, c.fill); m { sh(circle(50f, 178f, 6f), c.accent, 4f) } }
            8 -> locsBack(c)
        }
        return
    }
    when (style) {
        0 -> u(CurlsBack, c.fill)
        1 -> { u(PuffBack, c.fill); st("M44 30 C46 22 52 17 60 16", c.shine, 3f); st("M156 30 C154 22 148 17 140 16", c.shine, 3f) }
        2 -> u(AfroBack, c.fill)
        3 -> u("M48 96 C40 46 66 20 100 20 C134 20 160 46 152 96 L158 166 C158 180 146 184 138 180 L62 180 C54 184 42 180 42 166Z", c.fill)
        4 -> u(
            "M48 92 C40 44 66 22 100 22 C134 22 160 44 152 92 C158 108 150 118 156 132 C162 146 150 154 156 164 C146 174 134 168 128 172 L72 172 C66 168 54 174 44 164 C50 154 38 146 44 132 C50 118 42 108 48 92Z",
            c.fill
        )
        5 -> u("M46 100 C38 44 66 22 100 22 C134 22 162 44 154 100 C156 120 152 134 146 140 L54 140 C48 134 44 120 46 100Z", c.fill)
        6 -> { u(BunBack, c.fill); st("M90 22 C94 14 104 14 108 20", c.shine, 3f) }
        7 -> { u(BraidsBack, c.fill); m { sh(circle(50f, 178f, 6f), c.accent, 4f) } }
        8 -> { u(LocsBackDome, c.fill); locsBack(c) }
        20 -> { u(ManBunBack, c.fill); st("M94 22 C98 14 106 14 109 21", c.shine, 3f) }
        21 -> u(CurlyTopBack, c.fill)
    }
}

private fun DrawScope.hairFront(style: Int, c: AvHair, low: Boolean) {
    if (low) {
        // Under a hat only a short tuft shows, for every style that has hair in front.
        if (style in listOf(6, 9, 10, 11, 12, 13) || style in NewShortStyles) u(LowTuft, c.fill)
        return
    }
    when (style) {
        0 -> {
            u(CurlsFront, c.fill)
            st("M62 56 a4 4 0 1 1 4 4", c.shine, 2.8f); st("M78 44 a4 4 0 1 1 4 4", c.shine, 2.8f); st("M96 40 a4 4 0 1 1 4 4", c.shine, 2.8f)
            st("M118 44 a4 4 0 1 0 -4 4", c.shine, 2.8f); st("M138 56 a4 4 0 1 0 -4 4", c.shine, 2.8f)
        }
        1 -> {
            f(
                "M52 92 C46 46 74 30 100 30 C126 30 154 46 148 92 C142 72 132 62 120 58 C108 64 92 64 80 58 C68 62 58 72 52 92Z", c.fill,
                "M52 92 C58 72 68 62 80 58 C92 64 108 64 120 58 C132 62 142 72 148 92"
            )
            st("M70 56 C78 44 90 38 100 37", c.shine, 3f); st("M130 56 C122 44 110 38 100 37", c.shine, 3f)
            m { sh(circle(76f, 44f, 6.5f), c.accent, 4.5f) }
        }
        2 -> {
            f(
                "M54 84 C48 50 72 38 100 38 C128 38 152 50 146 84 C142 68 134 60 122 56 C110 62 90 62 78 56 C66 60 58 68 54 84Z", c.fill,
                "M54 84 C58 68 66 60 78 56 C90 62 110 62 122 56 C134 60 142 68 146 84"
            )
            st("M72 50 C80 44 90 42 98 42", c.shine, 3f); st("M128 50 C120 44 110 42 102 42", c.shine, 3f)
        }
        3 -> {
            m {
                f(
                    "M100 28 C68 28 50 56 48 96 L46 158 C46 170 62 170 62 158 L64 112 C66 84 80 62 100 46Z", c.fill,
                    "M100 46 C80 62 66 84 64 112 L62 158 C62 170 46 170 46 158"
                )
            }
            st("M98 40 C80 50 68 74 62 120", c.shine, 3f); st("M102 40 C120 50 132 74 138 120", c.shine, 3f)
            st("M58 130 L55 156", c.shine, 3f); st("M142 130 L145 156", c.shine, 3f)
        }
        4 -> {
            f(
                "M52 104 C44 52 70 32 100 32 C130 32 156 52 148 104 C146 84 136 66 118 58 C100 50 82 58 70 72 C60 84 54 94 52 104Z", c.fill,
                "M148 104 C146 84 136 66 118 58 C100 50 82 58 70 72 C60 84 54 94 52 104"
            )
            st("M48 126 C54 134 48 142 54 150", c.shine, 3f); st("M152 126 C146 134 152 142 146 150", c.shine, 3f)
        }
        5 -> {
            f(
                "M50 132 C44 56 66 30 100 30 C134 30 156 56 150 132 L136 132 C136 108 134 90 130 72 C112 80 88 80 70 72 C66 90 64 108 64 132Z", c.fill,
                "M136 132 C136 108 134 90 130 72 C112 80 88 80 70 72 C66 90 64 108 64 132"
            )
            st("M96 36 C90 48 88 58 90 70", c.shine, 3f); st("M112 38 C112 50 114 60 118 70", c.shine, 3f)
            st("M56 100 L56 126", c.shine, 3f); st("M144 100 L144 126", c.shine, 3f)
        }
        6 -> {
            f(
                "M54 92 C50 46 72 32 100 32 C128 32 150 46 146 92 C142 72 134 62 124 58 C112 52 88 52 76 58 C66 62 58 72 54 92Z", c.fill,
                "M54 92 C58 72 66 62 76 58 C88 52 112 52 124 58 C134 62 142 72 146 92"
            )
            st("M70 58 C80 44 92 38 100 36", c.shine, 3f); st("M130 58 C120 44 108 38 100 36", c.shine, 3f)
            sh(rrect(84f, 34f, 32f, 11f, 5.5f), c.accent, 4.5f)
        }
        7 -> {
            f(
                "M54 92 C50 48 72 34 100 34 C128 34 150 48 146 92 C140 70 126 56 100 50 C74 56 60 70 54 92Z", c.fill,
                "M54 92 C60 70 74 56 100 50 C126 56 140 70 146 92"
            )
            st("M100 36 L100 50", c.shine, 3f); st("M92 40 C78 46 66 60 62 76", c.shine, 3f); st("M108 40 C122 46 134 60 138 76", c.shine, 3f)
        }
        8 -> {
            f(
                "M54 88 C50 46 72 32 100 32 C128 32 150 46 146 88 C142 72 134 62 124 58 C112 66 106 66 100 60 C94 66 88 66 76 58 C66 62 58 72 54 88Z", c.fill,
                "M54 88 C58 72 66 62 76 58 C88 66 94 66 100 60 C106 66 112 66 124 58 C134 62 142 72 146 88"
            )
            st("M100 33 L100 56", AvInk, 3.5f)
            m { st("M92 38 C82 44 74 52 70 62", c.shine, 2.8f); st("M82 34 C72 40 64 50 60 62", c.shine, 2.8f) }
            m {
                loc(55f, 62f, 10f, 140f, c.fill); st("M60 76 L60 128", c.shine, 2.4f)
                loc(43f, 66f, 11f, 176f, c.fill); st("M48.5 80 L48.5 164", c.shine, 2.4f)
                loc(32f, 72f, 11f, 158f, c.fill); st("M37.5 86 L37.5 148", c.shine, 2.4f)
            }
        }
        9 -> {
            u("M54 98 C46 50 68 26 100 26 C132 26 156 48 146 98 C142 82 136 72 128 66 C112 70 92 66 78 56 C74 70 66 84 60 102Z", c.fill)
            st("M96 32 C110 36 120 46 126 62", c.shine, 3f); st("M84 34 C92 40 98 48 102 56", c.shine, 3f)
        }
        10 -> {
            u("M55 84 C50 48 72 34 100 34 C128 34 150 48 145 84 C142 68 130 58 100 57 C70 58 58 68 55 84Z", c.fill)
            st("M76 46 L80 50", c.shine, 2.5f); st("M96 42 L99 47", c.shine, 2.5f); st("M118 46 L121 51", c.shine, 2.5f)
            st("M66 60 L68 65", c.shine, 2.5f); st("M132 60 L134 65", c.shine, 2.5f)
        }
        11 -> {
            u("M54 100 C44 52 66 26 100 26 C134 26 156 46 146 100 C142 84 138 74 132 66 C112 68 94 62 80 52 C76 66 68 84 60 104Z", c.fill)
            st("M82 34 C86 42 86 48 82 52", c.shine, 3f); st("M92 32 C106 36 120 44 128 58", c.shine, 3f); st("M100 30 C114 32 126 40 134 54", c.shine, 3f)
        }
        12 -> {
            u("M54 100 C44 54 62 34 90 30 C94 12 126 6 146 20 C160 32 154 62 146 100 C142 84 138 74 130 68 C112 70 94 64 80 56 C76 70 68 86 60 104Z", c.fill)
            st("M84 34 C92 24 112 18 130 24", c.shine, 3f); st("M92 44 C104 34 122 32 138 40", c.shine, 3f); st("M100 54 C114 46 130 46 142 54", c.shine, 3f)
        }
        13 -> {
            u(
                "M54 98 C46 74 50 54 56 44 L50 24 L68 34 L74 12 L90 30 L102 8 L114 30 L130 12 L134 34 L152 24 L146 46 C152 58 154 78 146 98 C142 82 136 72 128 66 L116 74 L104 62 L92 72 L80 60 L70 70 C64 78 58 88 54 98Z",
                c.fill
            )
            st("M84 36 L88 44", c.shine, 3f); st("M104 22 L106 34", c.shine, 3f); st("M122 36 L118 44", c.shine, 3f)
        }
        15 -> { // crew cut
            u("M54 90 C48 50 56 28 76 27 L124 27 C144 28 152 50 146 90 C143 72 136 60 124 55 C112 52 88 52 76 55 C64 60 57 72 54 90Z", c.fill)
            st("M72 42 L75 48", c.shine, 2.6f); st("M88 36 L90 43", c.shine, 2.6f); st("M104 36 L105 43", c.shine, 2.6f)
            st("M120 40 L122 47", c.shine, 2.6f); st("M132 48 L134 54", c.shine, 2.6f); st("M66 54 L68 60", c.shine, 2.6f)
        }
        16 -> { // fade
            fadeCap(c)
            u("M64 68 C56 44 66 24 100 24 C134 24 144 44 136 68 C133 58 126 52 112 50 C100 48 84 50 76 53 C69 56 65 62 64 68Z", c.fill)
            st("M78 38 L81 45", c.shine, 2.6f); st("M94 31 L96 40", c.shine, 2.6f); st("M112 32 L113 41", c.shine, 2.6f); st("M127 42 L128 49", c.shine, 2.6f)
        }
        17 -> { // high-top fade
            fadeCap(c)
            u("M64 70 C58 46 60 22 64 12 C82 6 118 6 136 12 C140 22 142 46 136 70 C132 60 126 55 112 53 C100 51 84 53 76 56 C69 59 65 64 64 70Z", c.fill)
            st("M72 18 C92 13 108 13 128 18", c.shine, 3f); st("M80 30 L82 38", c.shine, 2.6f); st("M98 26 L99 36", c.shine, 2.6f)
            st("M116 30 L118 38", c.shine, 2.6f); st("M70 46 L72 54", c.shine, 2.6f); st("M128 46 L130 54", c.shine, 2.6f)
        }
        18 -> { // undercut
            fadeCap(c)
            u("M62 70 C52 42 68 22 100 20 C132 18 154 32 150 58 C148 66 144 70 140 70 C136 58 126 52 114 51 C98 50 82 52 72 60 C68 63 65 66 62 70Z", c.fill)
            st("M84 28 C102 22 126 25 142 40", c.shine, 3f); st("M76 40 C96 31 120 34 138 52", c.shine, 3f)
            st("M74 52 C92 42 108 44 124 51", c.shine, 3f); st("M82 30 C86 40 86 46 82 52", AvInk, 3f)
        }
        19 -> { // slicked back
            u("M52 92 C42 44 68 22 100 22 C132 22 158 44 148 92 C145 76 138 64 126 56 C116 50 84 50 74 56 C62 64 55 76 52 92Z", c.fill)
            m {
                st("M76 55 C70 42 77 31 92 25", c.shine, 3f); st("M88 52 C84 42 90 33 98 28", c.shine, 3f); st("M64 62 C58 50 62 38 72 30", c.shine, 3f)
            }
        }
        20 -> { // man bun
            fadeCap(c)
            f(
                "M56 80 C52 48 72 36 100 36 C128 36 148 48 144 80 C141 68 134 60 124 56 C112 52 88 52 76 56 C66 60 59 68 56 80Z", c.fill,
                "M56 80 C59 68 66 60 76 56 C88 52 112 52 124 56 C134 60 141 68 144 80"
            )
            m { st("M78 54 C80 44 88 38 96 35", c.shine, 3f) }
            sh(rrect(90f, 34f, 20f, 8f, 4f), c.accent, 4.5f)
        }
        21 -> { // curly top
            fadeCap(c)
            u(CurlyTopFront, c.fill)
            st("M60 56 a3.5 3.5 0 1 1 3.5 3.5", c.shine, 2.6f); st("M74 46 a3.5 3.5 0 1 1 3.5 3.5", c.shine, 2.6f); st("M96 42 a3.5 3.5 0 1 1 3.5 3.5", c.shine, 2.6f)
            st("M118 46 a3.5 3.5 0 1 0 -3.5 3.5", c.shine, 2.6f); st("M133 58 a3.5 3.5 0 1 0 -3.5 3.5", c.shine, 2.6f)
        }
        22 -> { // cornrows
            u("M55 88 C48 48 70 30 100 30 C130 30 152 48 145 88 C142 70 130 58 100 57 C70 58 58 70 55 88Z", c.fill)
            st("M100 57 L100 31", c.shine, 3.2f)
            m { st("M86 57 C85 48 86 40 90 33", c.shine, 3.2f); st("M72 61 C68 52 70 42 78 35", c.shine, 3.2f); st("M62 70 C58 60 60 50 66 43", c.shine, 3.2f) }
            m { st("M93 52 L90 48 M92 44 L89 40", AvInk, 2.2f); st("M79 52 L76 48 M78 44 L75 40", AvInk, 2.2f) }
        }
        23 -> { // waves
            u("M55 86 C49 48 72 32 100 32 C128 32 151 48 145 86 C142 70 130 58 100 57 C70 58 58 70 55 86Z", c.fill)
            st("M68 54 q6 -6 12 0 t12 0 t12 0 t12 0 t12 0", c.shine, 2.6f)
            st("M70 46 q6 -6 12 0 t12 0 t12 0 t12 0 t10 0", c.shine, 2.6f)
            st("M78 38 q6 -6 12 0 t12 0 t12 0", c.shine, 2.6f)
        }
        24 -> { // mohawk
            fadeCap(c)
            u("M84 62 L80 36 L84 20 L91 26 L94 8 L100 20 L106 8 L109 26 L116 20 L120 36 L116 62 C108 56 92 56 84 62Z", c.fill)
            st("M92 32 L93 52", c.shine, 2.8f); st("M100 26 L100 50", c.shine, 2.8f); st("M108 32 L107 52", c.shine, 2.8f)
        }
    }
}

// ---- Clothes ----

private val DotCentres = listOf(52f to 186f, 74f to 178f, 96f to 190f, 122f to 180f, 146f to 188f, 60f to 200f, 86f to 200f, 134f to 200f)
private const val NeckLine = "M80 152 C84 172 116 172 120 152"

private fun DrawScope.clothesBack(style: Int, a: Color) {
    when (style) {
        0 -> sh(BodyD, a)
        1 -> {
            sh("M58 156 C54 128 78 122 100 122 C122 122 146 128 142 156Z", AvInk)
            sh(BodyD, AvInk)
            st("M62 200 C66 186 78 180 100 180 C122 180 134 186 138 200", AvLightLine, 3f)
        }
        2 -> sh(BodyD, a)
        3 -> { sh(BodyD, AvPaper); for ((x, y) in DotCentres) dot(x, y, 4.2f, a) }
        4 -> { sh(BodyD, AvPaper); sh("M24 180 L176 180 L177 191 L23 191Z", a, 4f) }
        5 -> { sh(BodyD, AvInk); st("M62 200 C66 188 78 183 100 183", AvLightLine, 3f) }
    }
}

private fun DrawScope.clothesFront(style: Int, a: Color) {
    when (style) {
        0, 3 -> st(NeckLine, AvInk, 4f)
        1 -> {
            st("M76 152 C80 174 120 174 124 152", AvLightLine, 3.5f)
            st("M91 166 L88 190", a, 4f); st("M109 166 L112 190", a, 4f)
            dot(88f, 191f, 3.6f, a, AvInk, 2.5f); dot(112f, 191f, 3.6f, a, AvInk, 2.5f)
        }
        2 -> {
            m { sh("M86 146 L100 172 L75 175 L66 156Z", AvPaper, 4.5f) }
            st("M100 174 L100 200", AvInk, 3f)
            dot(100f, 184f, 2.6f, AvInk); dot(100f, 195f, 2.6f, AvInk)
        }
        4 -> {
            sh("M76 146 C74 170 126 170 124 146 C114 152 86 152 76 146Z", AvPaper, 4.5f)
            for (x in listOf(84f, 92f, 100f, 108f, 116f)) st("M$x 154 L$x 163", AvInk, 2.5f)
        }
        5 -> {
            sh("M104 166 L109 198 L130 192 L124 160Z", a)
            st("M111 182 L125 178", AvInk, 3f)
            sh("M68 148 C64 170 90 178 100 178 C110 178 136 170 132 148 C120 156 80 156 68 148Z", a)
            st("M78 160 C84 166 92 169 98 170", AvInk, 3f)
        }
    }
}

// ---- Headwear ----

private const val HijabBackD = "M100 14 C58 14 44 46 44 86 C44 112 38 134 24 158 C20 168 24 180 36 184 C60 192 140 192 164 184 C176 180 180 168 176 158 C162 134 156 112 156 86 C156 46 142 14 100 14Z"
private val HijabFrame = evenOdd(
    "M100 20 C64 20 48 48 48 84 C48 120 62 150 100 156 C138 150 152 120 152 84 C152 48 136 20 100 20Z M100 52 C122 52 136 72 136 96 C136 118 122 136 100 138 C78 136 64 118 64 96 C64 72 78 52 100 52Z"
)

private fun DrawScope.headwearBack(headwear: Int, a: Color) {
    if (headwear == HeadHijab) {
        sh(HijabBackD, a)
        st("M40 150 C44 166 56 178 74 184", AvInk, 3.2f); st("M160 150 C156 166 144 178 126 184", AvInk, 3.2f); st("M30 168 C40 176 54 182 66 186", AvInk, 3.2f)
    }
}

private fun DrawScope.headwearFront(headwear: Int, a: Color) {
    when (headwear) {
        HeadHijab -> {
            drawPath(HijabFrame, a)
            st("M100 52 C122 52 136 72 136 96 C136 118 122 136 100 138 C78 136 64 118 64 96 C64 72 78 52 100 52Z", AvInk, SW)
            st("M56 126 C62 146 82 158 100 158 C118 158 138 146 144 126", AvInk, 3.2f); st("M64 40 C74 28 90 24 104 24", AvInk, 3.2f)
            st("M60 70 C66 56 74 48 82 44", AvInk, 3f); st("M140 70 C134 56 126 48 118 44", AvInk, 3f)
        }
        HeadTurban -> {
            sh("M46 88 C40 40 66 12 100 12 C134 12 160 40 154 88 C140 80 126 72 100 70 C74 72 60 80 46 88Z", a)
            st("M52 66 C70 46 100 34 142 32", AvInk, 3.5f); st("M47 48 C66 30 98 20 130 20", AvInk, 3.5f)
            sh("M44 90 C58 66 86 58 124 58 C134 62 142 70 154 88 C140 76 124 72 100 72 C76 72 60 80 44 90Z", a, 4.5f)
            st("M70 72 C84 62 104 60 120 62", AvInk, 3f); st("M104 58 C120 44 138 40 150 44", AvInk, 3.2f)
        }
        3 -> { // beret
            sh("M44 68 C38 40 66 18 104 20 C140 22 160 42 152 64 C142 74 56 76 44 68Z", a)
            st("M104 20 L109 11", AvInk, 5f); st("M58 56 C68 40 88 32 112 31", AvInk, 3.2f); st("M60 66 C80 70 120 70 144 64", AvInk, 3f)
        }
        4 -> { // cap forwards
            sh("M52 66 C46 34 72 18 100 18 C128 18 154 34 148 66Z", a)
            st("M100 20 L100 66", AvInk, 3.2f); st("M76 26 C68 38 66 52 68 66", AvInk, 3.2f); st("M124 26 C132 38 134 52 132 66", AvInk, 3.2f)
            dot(100f, 18f, 4.5f, AvInk)
            sh("M50 64 C68 72 132 72 150 64 C152 76 128 82 100 82 C72 82 48 76 50 64Z", AvPaper)
        }
        5 -> { // cap backwards
            sh("M52 68 C46 34 72 18 100 18 C128 18 154 34 148 68 C128 74 72 74 52 68Z", a)
            st("M100 20 L100 62", AvInk, 3.2f); st("M76 26 C68 38 66 52 68 66", AvInk, 3.2f); st("M124 26 C132 38 134 52 132 66", AvInk, 3.2f)
            dot(100f, 18f, 4.5f, AvInk)
            sh("M88 60 L112 60 L110 74 L90 74Z", AvPaper, 4f)
            dot(100f, 67f, 2.4f, AvInk)
        }
        6 -> { // beanie
            sh("M52 68 C46 34 70 14 100 14 C130 14 154 34 148 68Z", a)
            sh("M46 66 C46 54 154 54 154 66 L154 72 C154 80 46 80 46 72Z", AvPaper)
            for (i in 0 until 8) { val x = 58f + 12f * i; st("M$x 62 L$x 74", AvInk, 2.8f) }
        }
        7 -> { // bucket hat
            sh("M62 62 C58 32 78 18 100 18 C122 18 142 32 138 62Z", a)
            sh("M30 68 C38 48 162 48 170 68 C172 82 140 80 100 80 C60 80 28 82 30 68Z", a)
            st("M62 54 C82 60 118 60 138 54", AvInk, 3.2f)
        }
    }
}

// ---- Glasses, beards and extras ----

private val RoundLens = listOf(circle(81f, 94f, 14f), circle(119f, 94f, 14f))
private val SquareLens = listOf(rrect(65f, 82f, 31f, 24f, 7f), rrect(104f, 82f, 31f, 24f, 7f))
private val SunLenses = listOf(
    p("M64 84 L97 84 L95 98 C93 108 71 108 67 98Z"),
    p("M103 84 L136 84 L133 98 C129 108 107 108 105 98Z")
)
private val LensTint = AvPaper.copy(alpha = .35f)

private fun DrawScope.glasses(style: Int) {
    when (style) {
        1 -> {
            for (l in RoundLens) { drawPath(l, LensTint); stroke(l, AvInk, 4.5f) }
            st("M94.5 91 Q100 87 105.5 91", AvInk, 4.5f); st("M67 90 L57 87", AvInk, 4f); st("M133 90 L143 87", AvInk, 4f)
        }
        2 -> {
            for (l in SquareLens) { drawPath(l, LensTint); stroke(l, AvInk, 4.5f) }
            st("M96 90 Q100 88 104 90", AvInk, 4.5f); st("M65 90 L57 88", AvInk, 4f); st("M135 90 L143 88", AvInk, 4f)
        }
        3 -> {
            for (l in SunLenses) { drawPath(l, AvInk); stroke(l, AvInk, 4.5f) }
            st("M97 87 Q100 85 103 87", AvInk, 4.5f); st("M64 87 L57 86", AvInk, 4f); st("M136 87 L143 86", AvInk, 4f)
            st("M72 90 L80 90", AvPaper.copy(alpha = .7f), 2.6f); st("M111 90 L119 90", AvPaper.copy(alpha = .7f), 2.6f)
        }
    }
}

private const val BeardFullD = "M55 98 C55 128 72 156 100 156 C128 156 145 128 145 98 C141 106 138 112 133 118 C128 134 116 143 100 143 C84 143 72 134 67 118 C62 112 59 106 55 98Z"
private const val BeardShortD = "M55 100 C56 124 74 148 100 148 C126 148 144 124 145 100 C141 108 138 114 133 120 C128 134 116 140 100 140 C84 140 72 134 67 120 C62 114 59 108 55 100Z"
private const val MoustacheD = "M71 115 C75 104 92 106 100 109 C108 106 125 104 129 115 C121 120 110 115 100 117 C90 115 79 120 71 115Z"

private val StubbleDots: List<Offset> = (0 until 46).map { i ->
    val a = (i * 47) % 100 / 100f
    val b = (i * 29) % 100 / 100f
    Offset(62f + a * 76f, 108f + b * 30f)
}

private fun DrawScope.beard(style: Int, colour: Color, face: AvFace) {
    when (style) {
        BeardStubble -> clipPath(p(face.d)) {
            drawPath(p(BeardShortD), colour.copy(alpha = .45f))
            for (o in StubbleDots) drawCircle(AvInk.copy(alpha = .45f), 1.3f, o)
        }
        BeardShort -> sh(BeardShortD, colour)
        BeardFull -> sh(BeardFullD, colour)
    }
}

private val FreckleDots = listOf(65f to 100f, 72f to 103f, 79f to 99f, 69f to 107f)

private fun DrawScope.headphones(a: Color) {
    val band = "M48 98 C42 40 68 14 100 14 C132 14 158 40 152 98"
    st(band, AvInk, 13f)
    st(band, a, 5.5f)
    m { sh(rrect(35f, 80f, 19f, 38f, 9.5f), a) }
}

// ---- Assembly ----

private fun tintFor(accent: Color): Color = lerp(accent, Color.White, .78f)

/**
 * Draws [spec] into a square of [side] pixels at the origin of this scope: a light tint of the
 * accent behind the person, drawn over the whole square. Callers clip it to a circle or rounded
 * square; the picture sent to friends keeps the square. The art is cached, so it is cheap enough
 * for the lists and the maker's grid.
 */
internal fun DrawScope.drawAvatar(spec: AvatarSpec, side: Float = size.minDimension) {
    val s = spec.sanitised()
    val plan = s.plan()
    val accent = AvatarColours[s.accent]
    drawRect(tintFor(accent), Offset.Zero, Size(side, side))
    withTransform({
        scale(side / 200f, side / 200f, Offset.Zero)
        clipRect(0f, 0f, 200f, 200f)
    }) {
        val skin = Skins[s.skin]
        val outline = if (s.skin >= 4) AvLiftedInk else AvInk
        val face = Faces[s.face]
        val fills = HairFills.getOrNull(s.hairColour)
        val hair = AvHair(fills?.first ?: accent, fills?.second ?: AvInk, accent)

        clothesBack(s.clothes, accent)
        if (plan.showHair) hairBack(s.hair, hair, plan.lowHair)
        if (!plan.showNeckAndEars) headwearBack(s.headwear, accent)
        else {
            sh(NeckD, skin.fill, SW, outline)
            clothesFront(s.clothes, accent)
        }
        if (plan.showNeckAndEars) m { sh(ellipse(face.earX, 96f, 8.5f, 11.5f), skin.fill, SW, outline) }
        sh(p(face.d), skin.fill, SW, outline)
        val blush = if (s.accent in listOf(0, 1, 3)) Color(0xFFFF7E6B) else accent
        m { drawPath(ellipse(71f, 108f, 7f, 4.6f), blush.copy(alpha = .42f)) }
        eyes(s.eyes)
        st("M99 101 C96.5 106 97 108.5 101.5 108.5", AvInk, 3.5f)
        val beardFill = beardColour(hair.fill)
        if (plan.showBeard) beard(s.beard, beardFill, face)
        mouth(s.mouth)
        if (plan.showBeard && s.beard != BeardStubble) sh(MoustacheD, beardFill, 4.5f)
        if (s.extra == ExtraFreckles) {
            m { for ((x, y) in FreckleDots) drawCircle(skin.freckle, 1.6f, Offset(x, y)) }
            drawCircle(skin.freckle, 1.8f, Offset(94f, 101f)); drawCircle(skin.freckle, 1.8f, Offset(106f, 101f))
        }
        if (s.extra == ExtraNoseRing) drawCircle(AvInk, 3.1f, Offset(106.5f, 108f), style = Stroke(2.6f))
        if (plan.showHair) hairFront(s.hair, hair, plan.lowHair)
        glasses(s.glasses)
        if (plan.showEarrings) {
            if (s.extra == ExtraHoops) m {
                drawCircle(AvInk, 7.5f, Offset(face.earX - 3f, 118f), style = Stroke(5.5f))
                drawCircle(accent, 7.5f, Offset(face.earX - 3f, 118f), style = Stroke(2f))
            }
            else m { dot(face.earX, 107f, 3.6f, accent, AvInk, 2.6f) }
        }
        if (plan.showHeadwear) headwearFront(s.headwear, accent)
        if (s.extra == ExtraHeadphones) headphones(accent)
    }
}
