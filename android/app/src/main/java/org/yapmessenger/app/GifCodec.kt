package org.yapmessenger.app

import java.io.ByteArrayOutputStream

/*
 * A small GIF reader and writer, used to make a GIF that is too big to send small enough to send, without raising the attachment limit.
 * Android can read GIFs but has no GIF or animated-WebP encoder, so this does both. It works on plain bytes and ARGB pixels (no Android
 * classes), so it is tested on the computer. The result keeps looping: frames are scaled down, some are dropped (their time added to the
 * frame that is kept) and the colours are reduced, step by step, until the file fits.
 */

/** One scaled frame: ARGB pixels and how long it shows, in hundredths of a second. */
internal class GifFrame(val pixels: IntArray, val delayCs: Int)

/** A GIF read into frames of [width] x [height] pixels. */
internal class GifFrames(val width: Int, val height: Int, val frames: List<GifFrame>)

private class GifBlock(
    val left: Int, val top: Int, val w: Int, val h: Int, val interlaced: Boolean, val palette: IntArray?,
    val minCode: Int, val dataStart: Int, val delayCs: Int, val disposal: Int, val transparent: Int
)

private fun ByteArray.le16(at: Int) = (this[at].toInt() and 255) or ((this[at + 1].toInt() and 255) shl 8)

/** True when [bytes] starts with the GIF87a or GIF89a header. */
internal fun hasGifHeader(bytes: ByteArray) = bytes.size > 13 && bytes[0] == 'G'.code.toByte() && bytes[1] == 'I'.code.toByte() &&
    bytes[2] == 'F'.code.toByte() && bytes[3] == '8'.code.toByte() && (bytes[4] == '7'.code.toByte() || bytes[4] == '9'.code.toByte()) && bytes[5] == 'a'.code.toByte()

private class GifStructure(val width: Int, val height: Int, val global: IntArray?, val blocks: List<GifBlock>)

private fun readPalette(b: ByteArray, at: Int, count: Int): IntArray =
    IntArray(count) { 0xFF000000.toInt() or ((b[at + it * 3].toInt() and 255) shl 16) or ((b[at + it * 3 + 1].toInt() and 255) shl 8) or (b[at + it * 3 + 2].toInt() and 255) }

private fun skipSubBlocks(b: ByteArray, from: Int): Int {
    var p = from
    while (p < b.size) { val n = b[p].toInt() and 255; p += 1 + n; if (n == 0) break }
    return p
}

private fun parse(b: ByteArray): GifStructure? {
    if (!hasGifHeader(b)) return null
    val width = b.le16(6); val height = b.le16(8)
    val packed = b[10].toInt() and 255
    var pos = 13
    var global: IntArray? = null
    if (packed and 0x80 != 0) {
        val n = 2 shl (packed and 7)
        if (pos + n * 3 > b.size) return null
        global = readPalette(b, pos, n); pos += n * 3
    }
    val blocks = ArrayList<GifBlock>()
    var delay = 10; var disposal = 0; var transparent = -1
    while (pos < b.size) {
        when (b[pos].toInt() and 255) {
            0x21 -> {
                if (pos + 2 >= b.size) break
                val label = b[pos + 1].toInt() and 255
                pos += 2
                if (label == 0xF9 && pos + 5 < b.size) {
                    val gp = b[pos + 1].toInt() and 255
                    delay = b.le16(pos + 2); disposal = (gp shr 2) and 7
                    transparent = if (gp and 1 != 0) b[pos + 4].toInt() and 255 else -1
                }
                pos = skipSubBlocks(b, pos)
            }
            0x2C -> {
                if (pos + 10 >= b.size) break
                val left = b.le16(pos + 1); val top = b.le16(pos + 3); val w = b.le16(pos + 5); val h = b.le16(pos + 7)
                val pk = b[pos + 9].toInt() and 255
                pos += 10
                var local: IntArray? = null
                if (pk and 0x80 != 0) {
                    val n = 2 shl (pk and 7)
                    if (pos + n * 3 > b.size) break
                    local = readPalette(b, pos, n); pos += n * 3
                }
                if (pos >= b.size) break
                val minCode = b[pos].toInt() and 255; pos++
                blocks += GifBlock(left, top, w, h, pk and 0x40 != 0, local, minCode, pos, delay, disposal, transparent)
                pos = skipSubBlocks(b, pos)
                delay = 10; disposal = 0; transparent = -1
            }
            0x3B -> break
            else -> break
        }
    }
    return if (width > 0 && height > 0 && blocks.isNotEmpty()) GifStructure(width, height, global, blocks) else null
}

/** The LZW-compressed picture data of one frame, as colour indexes (or null if it is damaged). */
private fun lzwDecode(b: ByteArray, dataStart: Int, minCode: Int, count: Int): ByteArray? {
    if (minCode < 1 || minCode > 11) return null
    val clear = 1 shl minCode; val eoi = clear + 1
    val prefix = ShortArray(4096); val suffix = ByteArray(4096); val stack = ByteArray(4097)
    for (i in 0 until clear) suffix[i] = i.toByte()
    val out = ByteArray(count); var outPos = 0
    var codeSize = minCode + 1; var mask = (1 shl codeSize) - 1; var available = eoi + 1
    var oldCode = -1; var first = 0
    var p = dataStart; var remaining = 0; var bitBuf = 0; var bitCnt = 0
    fun nextByte(): Int {
        if (remaining == 0) { if (p >= b.size) return -1; val n = b[p].toInt() and 255; p++; if (n == 0) return -1; remaining = n }
        if (p >= b.size) return -1
        remaining--; return b[p++].toInt() and 255
    }
    while (outPos < count) {
        while (bitCnt < codeSize) { val nb = nextByte(); if (nb < 0) return if (outPos > 0) out else null; bitBuf = bitBuf or (nb shl bitCnt); bitCnt += 8 }
        val code = bitBuf and mask; bitBuf = bitBuf ushr codeSize; bitCnt -= codeSize
        if (code == clear) { codeSize = minCode + 1; mask = (1 shl codeSize) - 1; available = eoi + 1; oldCode = -1; continue }
        if (code == eoi) break
        if (oldCode == -1) { if (code >= clear) return null; out[outPos++] = code.toByte(); oldCode = code; first = code; continue }
        var c = code; var sp = 0
        if (c >= available) { if (c > available) return null; stack[sp++] = first.toByte(); c = oldCode }
        while (c >= clear) { stack[sp++] = suffix[c]; c = prefix[c].toInt() }
        first = suffix[c].toInt() and 255
        stack[sp++] = first.toByte()
        if (available < 4096) {
            prefix[available] = oldCode.toShort(); suffix[available] = first.toByte(); available++
            if ((available and mask) == 0 && available < 4096) { codeSize++; mask = (1 shl codeSize) - 1 }
        }
        oldCode = code
        while (sp > 0 && outPos < count) out[outPos++] = stack[--sp]
    }
    return out
}

/** Averages [src] down to [dw] x [dh] (never up). Colour is weighted by opacity, so see-through edges stay clean. */
internal fun scaleArgb(src: IntArray, sw: Int, sh: Int, dw: Int, dh: Int): IntArray {
    if (dw == sw && dh == sh) return src.copyOf()
    val out = IntArray(dw * dh)
    for (y in 0 until dh) {
        val y0 = y * sh / dh; val y1 = maxOf(y0 + 1, (y + 1) * sh / dh)
        for (x in 0 until dw) {
            val x0 = x * sw / dw; val x1 = maxOf(x0 + 1, (x + 1) * sw / dw)
            var a = 0; var r = 0; var g = 0; var bl = 0; var n = 0
            for (yy in y0 until y1) for (xx in x0 until x1) {
                val c = src[yy * sw + xx]; val al = c ushr 24
                a += al; r += ((c shr 16) and 255) * al; g += ((c shr 8) and 255) * al; bl += (c and 255) * al; n++
            }
            out[y * dw + x] = if (a == 0) 0 else ((a / n) shl 24) or ((r / a) shl 16) or ((g / a) shl 8) or (bl / a)
        }
    }
    return out
}

/**
 * Reads every frame of a GIF, joined up into whole pictures (disposal and see-through parts handled) and scaled so the long side is at
 * most [maxSide]. At most [maxFrames] are kept: when there are more, some are dropped and their time is added to the one kept.
 * Null if the file is not a readable GIF or is absurdly large.
 */
internal fun readGifFrames(bytes: ByteArray, maxSide: Int, maxFrames: Int): GifFrames? = try { decodeFrames(bytes, maxSide, maxFrames) } catch (_: Throwable) { null }

private fun decodeFrames(bytes: ByteArray, maxSide: Int, maxFrames: Int): GifFrames? = run {
    val g = parse(bytes)
    if (g == null || g.width.toLong() * g.height > 16_000_000L) null else {
        val longest = maxOf(g.width, g.height)
        val dw = if (longest <= maxSide) g.width else maxOf(1, g.width * maxSide / longest)
        val dh = if (longest <= maxSide) g.height else maxOf(1, g.height * maxSide / longest)
        val step = maxOf(1, (g.blocks.size + maxFrames - 1) / maxFrames)
        val canvas = IntArray(g.width * g.height)
        val kept = ArrayList<GifFrame>()
        var saved: IntArray? = null; var previous: GifBlock? = null
        for ((i, block) in g.blocks.withIndex()) {
            previous?.let { p ->
                when (p.disposal) {
                    2 -> for (y in p.top until minOf(g.height, p.top + p.h)) for (x in p.left until minOf(g.width, p.left + p.w)) canvas[y * g.width + x] = 0
                    3 -> saved?.copyInto(canvas)
                }
            }
            saved = if (block.disposal == 3) canvas.copyOf() else null
            val indexes = lzwDecode(bytes, block.dataStart, block.minCode, block.w * block.h)
            val palette = block.palette ?: g.global
            if (indexes == null || palette == null) { if (kept.isEmpty()) return null else break }
            for (row in 0 until block.h) {
                val y = block.top + (if (block.interlaced) interlacedRow(row, block.h) else row)
                if (y >= g.height) continue
                for (col in 0 until block.w) {
                    val x = block.left + col
                    if (x >= g.width) continue
                    val idx = indexes[row * block.w + col].toInt() and 255
                    if (idx != block.transparent && idx < palette.size) canvas[y * g.width + x] = palette[idx]
                }
            }
            val delay = if (block.delayCs <= 1) 10 else block.delayCs
            if (i % step == 0) kept += GifFrame(scaleArgb(canvas, g.width, g.height, dw, dh), delay)
            else kept[kept.size - 1] = GifFrame(kept.last().pixels, kept.last().delayCs + delay)
            previous = block
        }
        GifFrames(dw, dh, kept)
    }
}

/** The picture row that the [n]th stored row of an interlaced frame belongs to. */
private fun interlacedRow(n: Int, height: Int): Int {
    val pass1 = (height + 7) / 8; val pass2 = (height + 3) / 8; val pass3 = (height + 1) / 4
    return when {
        n < pass1 -> n * 8
        n < pass1 + pass2 -> (n - pass1) * 8 + 4
        n < pass1 + pass2 + pass3 -> (n - pass1 - pass2) * 4 + 2
        else -> (n - pass1 - pass2 - pass3) * 2 + 1
    }
}

// ---------------------------------------------------------------- writing

private fun rgb555(c: Int) = (((c shr 19) and 31) shl 10) or (((c shr 11) and 31) shl 5) or ((c shr 3) and 31)
private fun expand5(v: Int) = (v shl 3) or (v shr 2)

/** Up to [count] colours that stand for all the pixels (median cut over a 15-bit histogram), as 0xRRGGBB. */
private fun buildPalette(frames: List<IntArray>, count: Int): IntArray {
    val hist = IntArray(32768)
    for (f in frames) for (c in f) if ((c ushr 24) >= 128) hist[rgb555(c)]++
    val all = (0 until 32768).filter { hist[it] > 0 }.toIntArray()
    if (all.isEmpty()) return intArrayOf(0)
    val boxes = ArrayList<IntArray>(); boxes += all
    fun total(box: IntArray) = box.sumOf { hist[it].toLong() }
    while (boxes.size < count) {
        val pick = boxes.filter { it.size >= 2 }.maxByOrNull { total(it) } ?: break
        var rLo = 31; var rHi = 0; var gLo = 31; var gHi = 0; var bLo = 31; var bHi = 0
        for (c in pick) {
            val r = (c shr 10) and 31; val g = (c shr 5) and 31; val b = c and 31
            if (r < rLo) rLo = r; if (r > rHi) rHi = r; if (g < gLo) gLo = g; if (g > gHi) gHi = g; if (b < bLo) bLo = b; if (b > bHi) bHi = b
        }
        val axis = when { rHi - rLo >= gHi - gLo && rHi - rLo >= bHi - bLo -> 10; gHi - gLo >= bHi - bLo -> 5; else -> 0 }
        val sorted = pick.sortedBy { (it shr axis) and 31 }
        val half = total(pick) / 2
        var run = 0L; var cut = 1
        for ((i, c) in sorted.withIndex()) { run += hist[c]; if (run >= half) { cut = (i + 1).coerceIn(1, sorted.size - 1); break } }
        boxes.remove(pick)
        boxes += sorted.subList(0, cut).toIntArray(); boxes += sorted.subList(cut, sorted.size).toIntArray()
    }
    return IntArray(boxes.size) { k ->
        var n = 0L; var r = 0L; var g = 0L; var b = 0L
        for (c in boxes[k]) { val w = hist[c].toLong(); n += w; r += w * ((c shr 10) and 31); g += w * ((c shr 5) and 31); b += w * (c and 31) }
        (expand5((r / n).toInt()) shl 16) or (expand5((g / n).toInt()) shl 8) or expand5((b / n).toInt())
    }
}

private class BitWriter {
    val out = ByteArrayOutputStream()
    private var buf = 0; private var cnt = 0
    fun write(code: Int, bits: Int) {
        buf = buf or (code shl cnt); cnt += bits
        while (cnt >= 8) { out.write(buf and 255); buf = buf ushr 8; cnt -= 8 }
    }
    fun finish(): ByteArray { if (cnt > 0) out.write(buf and 255); return out.toByteArray() }
}

/** GIF's LZW compression of colour indexes with [minCode] bits, as one run of data (not yet cut into sub-blocks). */
private fun lzwEncode(pixels: ByteArray, minCode: Int): ByteArray {
    val clear = 1 shl minCode; val eoi = clear + 1
    val writer = BitWriter()
    val size = 9973
    val keys = IntArray(size); val codes = IntArray(size)
    var free = eoi + 1; var bits = minCode + 1; var maxCode = (1 shl bits) - 1
    var clearPending = false
    fun reset() { java.util.Arrays.fill(keys, -1) }
    reset()
    fun output(code: Int) {
        writer.write(code, bits)
        if (free > maxCode || clearPending) {
            if (clearPending) { bits = minCode + 1; maxCode = (1 shl bits) - 1; clearPending = false }
            else { bits++; maxCode = if (bits == 12) 4096 else (1 shl bits) - 1 }
        }
    }
    clearPending = true; output(clear)
    if (pixels.isEmpty()) { output(eoi); return writer.finish() }
    var prefix = pixels[0].toInt() and 255
    for (i in 1 until pixels.size) {
        val c = pixels[i].toInt() and 255
        val key = (prefix shl 8) or c
        var h = (key * 31) % size; if (h < 0) h += size
        var found = -1
        while (keys[h] != -1) { if (keys[h] == key) { found = codes[h]; break }; h = (h + 1) % size }
        if (found >= 0) { prefix = found; continue }
        output(prefix)
        prefix = c
        if (free < 4096) { keys[h] = key; codes[h] = free++ }
        else { reset(); free = eoi + 1; clearPending = true; output(clear) }
    }
    output(prefix); output(eoi)
    return writer.finish()
}

private fun ByteArrayOutputStream.le16(v: Int) { write(v and 255); write((v shr 8) and 255) }

private fun ByteArrayOutputStream.subBlocks(data: ByteArray) {
    var p = 0
    while (p < data.size) { val n = minOf(255, data.size - p); write(n); write(data, p, n); p += n }
    write(0)
}

/**
 * Writes frames (whole ARGB pictures, all [w] x [h]) as a looping GIF with at most [colours] colours. Only the part of each frame
 * that changed is stored, which keeps the file small. Pictures with see-through parts keep them.
 */
internal fun writeGif(frames: List<IntArray>, delaysCs: List<Int>, w: Int, h: Int, colours: Int): ByteArray {
    val palette = buildPalette(frames, colours.coerceIn(2, 255))
    val n = palette.size
    val transparent = n // the index kept for see-through and unchanged pixels
    val lut = IntArray(32768) { -1 }
    fun nearest(c: Int): Int {
        val key = rgb555(c)
        if (lut[key] >= 0) return lut[key]
        val r = expand5((key shr 10) and 31); val g = expand5((key shr 5) and 31); val b = expand5(key and 31)
        var best = 0; var bestD = Int.MAX_VALUE
        for (k in 0 until n) {
            val p = palette[k]
            val dr = r - ((p shr 16) and 255); val dg = g - ((p shr 8) and 255); val db = b - (p and 255)
            val d = dr * dr * 3 + dg * dg * 4 + db * db * 2
            if (d < bestD) { bestD = d; best = k }
        }
        lut[key] = best; return best
    }
    val hasAlpha = frames.any { f -> f.any { (it ushr 24) < 128 } }
    val bitsNeeded = maxOf(1, 32 - Integer.numberOfLeadingZeros(n)) // colours n + 1 transparent
    val tableSize = 1 shl maxOf(1, bitsNeeded)
    val minCode = maxOf(2, bitsNeeded)
    val out = ByteArrayOutputStream()
    out.write("GIF89a".toByteArray(Charsets.US_ASCII))
    out.le16(w); out.le16(h)
    out.write(0x80 or (7 shl 4) or (bitsNeeded - 1)); out.write(0); out.write(0)
    for (k in 0 until tableSize) { val p = if (k < n) palette[k] else 0; out.write((p shr 16) and 255); out.write((p shr 8) and 255); out.write(p and 255) }
    out.write(byteArrayOf(0x21, 0xFF.toByte(), 11)); out.write("NETSCAPE2.0".toByteArray(Charsets.US_ASCII)); out.write(byteArrayOf(3, 1, 0, 0, 0)) // loops for ever
    var previous: ByteArray? = null
    for ((i, f) in frames.withIndex()) {
        val idx = ByteArray(w * h) { val c = f[it]; if ((c ushr 24) < 128) transparent.toByte() else nearest(c).toByte() }
        var left = 0; var top = 0; var fw = w; var fh = h
        var pixels = idx
        val prev = previous
        if (!hasAlpha && prev != null) {
            var minX = w; var minY = h; var maxX = -1; var maxY = -1
            for (y in 0 until h) for (x in 0 until w) if (idx[y * w + x] != prev[y * w + x]) {
                if (x < minX) minX = x; if (x > maxX) maxX = x; if (y < minY) minY = y; if (y > maxY) maxY = y
            }
            if (maxX < 0) { left = 0; top = 0; fw = 1; fh = 1; pixels = byteArrayOf(transparent.toByte()) }
            else {
                left = minX; top = minY; fw = maxX - minX + 1; fh = maxY - minY + 1
                pixels = ByteArray(fw * fh) { val x = left + it % fw; val y = top + it / fw; if (idx[y * w + x] == prev[y * w + x]) transparent.toByte() else idx[y * w + x] }
            }
        }
        val disposal = if (hasAlpha) 2 else 1
        out.write(byteArrayOf(0x21, 0xF9.toByte(), 4, ((disposal shl 2) or 1).toByte())); out.le16(maxOf(2, delaysCs[i])); out.write(transparent); out.write(0)
        out.write(0x2C); out.le16(left); out.le16(top); out.le16(fw); out.le16(fh); out.write(0)
        out.write(minCode); out.subBlocks(lzwEncode(pixels, minCode))
        previous = idx
    }
    out.write(0x3B)
    return out.toByteArray()
}

/** The steps tried, gentlest first: the longest side in pixels, keep every nth frame, and the most colours. */
private val ShrinkSteps = listOf(
    Triple(320, 1, 255), Triple(320, 2, 255), Triple(256, 2, 255), Triple(256, 2, 128), Triple(200, 2, 128),
    Triple(200, 3, 128), Triple(160, 3, 64), Triple(128, 3, 64), Triple(96, 4, 32)
)

/**
 * Makes a GIF smaller than [limit] bytes, keeping it a looping animation, or returns null if even the smallest try is too big (or the
 * file cannot be read). Slow for a long GIF, so call it off the main thread.
 */
internal fun shrinkGif(bytes: ByteArray, limit: Int): ByteArray? {
    val base = readGifFrames(bytes, 320, 150) ?: return null
    var scaledSide = 320
    var scaled = base
    for ((side, every, colours) in ShrinkSteps) {
        if (side < scaledSide) {
            val longest = maxOf(base.width, base.height)
            val dw = if (longest <= side) base.width else maxOf(1, base.width * side / longest)
            val dh = if (longest <= side) base.height else maxOf(1, base.height * side / longest)
            scaled = GifFrames(dw, dh, base.frames.map { GifFrame(scaleArgb(it.pixels, base.width, base.height, dw, dh), it.delayCs) })
            scaledSide = side
        }
        val kept = ArrayList<IntArray>(); val delays = ArrayList<Int>()
        for ((i, f) in scaled.frames.withIndex()) {
            if (i % every == 0) { kept += f.pixels; delays += f.delayCs } else delays[delays.size - 1] = delays.last() + f.delayCs
        }
        val out = writeGif(kept, delays, scaled.width, scaled.height, colours)
        if (out.size <= limit) return out
    }
    return null
}
