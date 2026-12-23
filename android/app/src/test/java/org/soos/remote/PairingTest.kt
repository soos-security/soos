package org.soos.remote

import com.google.zxing.BarcodeFormat
import com.google.zxing.common.BitMatrix
import com.google.zxing.oned.Code128Writer
import com.google.zxing.qrcode.QRCodeWriter
import java.nio.ByteBuffer
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * The pairing rules of the unpaired screen and of the scan screen (GitHub #899, spec
 * AI/architect_spec_phone_pairing_first_try.md, matrix PPF4 to PPF8). Pure: no Android framework.
 *
 * `PairingInput.fromQr(text)` accepts exactly three payloads, all through `OriginPolicy`: the
 * enrollment URL `https://<host>.ts.net/#enroll=<code>` (what `soos-remote phone` prints), the bare
 * origin, and a `soos://pair?origin=` link. `PairingInput.fromTyped(raw)` accepts a host or an
 * https origin. `PendingEnroll` hands a scanned code to the launcher once, within 60 s, from
 * memory. `QrFrame.decode` reads QR codes only.
 */
class PairingTest {
    private val host = "pc.tail1234.ts.net"
    private val origin = "https://$host"
    private val code = "ABCDE-FGHJK"

    private fun assertTarget(expectedCode: String?, text: String) {
        val target = PairingInput.fromQr(text)
        assertNotNull(text, target)
        assertEquals(text, origin, target!!.origin)
        assertEquals(text, expectedCode, target.code)
    }

    @Test
    fun enrollQrGivesTheOriginAndTheCode() {
        assertTarget(code, "$origin/#enroll=$code")
        assertTarget(code, "$origin#enroll=$code")
        assertTarget(code, "https://PC.Tail1234.TS.NET/#enroll=$code")
        assertTarget("a", "$origin/#enroll=a")
        assertTarget("0123456789abcDEF", "$origin/#enroll=0123456789abcDEF")
    }

    @Test
    fun originQrAndPairLinkQrGiveTheOriginWithoutACode() {
        assertTarget(null, origin)
        assertTarget(null, "$origin/")
        assertTarget(null, "soos://pair?origin=https%3A%2F%2F$host")
        assertTarget(null, "soos://pair?origin=https://$host")
    }

    @Test
    fun everythingElseIsNotAPairingCode() {
        val refused = listOf(
            "",
            " ",
            host,
            "//$host",
            "http://$host/#enroll=$code",
            "ftp://$host/#enroll=$code",
            "$origin/#enroll=",
            "$origin/#enroll=${"A".repeat(17)}",
            "$origin/#enroll=AB CD",
            "$origin/#enroll=AB_CD",
            "$origin/#enroll=AB&x=1",
            "$origin/#enroll=$code#x",
            "$origin/#enroll=$code/",
            "$origin/#Enroll=$code",
            "$origin/#other=$code",
            "$origin/#",
            "$origin/#$code",
            "$origin/path#enroll=$code",
            "$origin//#enroll=$code",
            "$origin/?x=1#enroll=$code",
            "$origin:443/#enroll=$code",
            "$origin:8443",
            "https://user@$host/#enroll=$code",
            "https://example.com/#enroll=$code",
            "https://$host.example.com/#enroll=$code",
            "https://ts.net/#enroll=$code",
            "$origin/#enroll=$code\n",
            " $origin/#enroll=$code",
            "$origin/#enroll=ABCDÉ",
            "$origin/#enroll=ABCD\u0000",
            "soos://pair?origin=http%3A%2F%2F$host",
            "soos://pair?origin=https%3A%2F%2F$host&code=$code",
            "soos://pair?origin=https%3A%2F%2F$host#enroll=$code",
            "soos://pair?origin=https%3A%2F%2F$host%2F%23enroll%3D$code",
            "soos://other?origin=https%3A%2F%2F$host",
            "SOOS://pair?origin=https%3A%2F%2F$host",
            "intent://pair?origin=https%3A%2F%2F$host#Intent;scheme=soos;package=org.soos.remote;end",
            "WIFI:S:home;T:WPA;P:secret;;",
            "javascript:alert(1)",
            "$origin/#enroll=$code${"A".repeat(1000)}",
            "A".repeat(PairingInput.MAX_QR + 1),
        )
        for (text in refused) {
            assertNull(text, PairingInput.fromQr(text))
        }
    }

    @Test
    fun qrTextIsBounded() {
        assertEquals(802, PairingInput.MAX_QR)
        // A percent-encoded link is still parsed by OriginPolicy; a text longer than the bound
        // is refused before any parsing.
        assertTarget(null, "soos://pair?origin=%68ttps%3A%2F%2F$host")
        assertNull(PairingInput.fromQr(origin + "/".repeat(PairingInput.MAX_QR)))
    }

    @Test
    fun typedAddressAcceptsAHostOrAnHttpsOrigin() {
        for (typed in listOf(
            host,
            "  $host  ",
            "$host/",
            origin,
            "$origin/",
            "Pc.Tail1234.TS.net",
            "HTTPS://$host",
            "\t$origin\n",
        )) {
            assertEquals(typed, origin, PairingInput.fromTyped(typed))
        }
        assertEquals("https://a.ts.net", PairingInput.fromTyped("a.ts.net"))
    }

    @Test
    fun typedAddressRefusesEverythingElse() {
        val refused = listOf(
            "",
            "   ",
            "http://$host",
            "ftp://$host",
            "https://https://$host",
            "$host:443",
            "$host/path",
            "$host//",
            "user@$host",
            "$host?x=1",
            "$host#enroll=$code",
            "$origin/#enroll=$code",
            "example.com",
            "ts.net",
            ".ts.net",
            "pc tail1234.ts.net",
            "pc.tail1234.ts.net.example.com",
            "soos://pair?origin=https%3A%2F%2F$host",
            "pç.tail1234.ts.net",
            "a".repeat(600) + ".ts.net",
            " ".repeat(2 * PairingInput.MAX_TYPED) + host,
        )
        for (typed in refused) {
            assertNull(typed, PairingInput.fromTyped(typed))
        }
        assertEquals(261, PairingInput.MAX_TYPED)
    }

    @Test
    fun validCodeMatchesTheWebPattern() {
        for (valid in listOf("A", "z", "0", "-", code, "0123456789abcDEF")) {
            assertTrue(valid, PairingInput.validCode(valid))
        }
        for (invalid in listOf("", "A".repeat(17), "AB_CD", "AB CD", "AB\nCD", "ÀB", "AB#", "AB/CD", "AB%41")) {
            assertFalse(invalid, PairingInput.validCode(invalid))
        }
    }

    @Test
    fun pendingEnrollIsTakenOnceWithinSixtySeconds() {
        assertEquals(60_000L, PendingEnroll.TTL_MS)
        // Nothing pending.
        PendingEnroll.put(null, 0)
        assertEquals("", PendingEnroll.take(0))
        // Taken once, at the very end of its lifetime.
        PendingEnroll.put(code, 1_000)
        assertEquals("/#enroll=$code", PendingEnroll.take(61_000))
        assertEquals("", PendingEnroll.take(61_000))
        // Expired: dropped, and the expired take clears it for good.
        PendingEnroll.put(code, 1_000)
        assertEquals("", PendingEnroll.take(61_001))
        assertEquals("", PendingEnroll.take(1_000))
        // A clock before the put never hands the code out.
        PendingEnroll.put(code, 5_000)
        assertEquals("", PendingEnroll.take(4_999))
        assertEquals("", PendingEnroll.take(5_000))
        // Only a well-formed code is kept; a later put replaces or clears.
        for (invalid in listOf("", "AB CD", "A".repeat(17), "$code#x", "$code/../x", "$code?x=1")) {
            PendingEnroll.put(invalid, 0)
            assertEquals(invalid, "", PendingEnroll.take(0))
        }
        PendingEnroll.put(code, 0)
        PendingEnroll.put(null, 1)
        assertEquals("", PendingEnroll.take(1))
        PendingEnroll.put(code, 0)
        PendingEnroll.put("ZZZZZ-ZZZZZ", 1)
        assertEquals("/#enroll=ZZZZZ-ZZZZZ", PendingEnroll.take(2))
        assertEquals("", PendingEnroll.take(2))
    }

    @Test
    fun stepsAreNumberedAndNameTheCommandOnlyAsTodaysWay() {
        val lines = PairingText.STEPS.split("\n")
        val numbered = lines.filter { it.isNotEmpty() && it[0].isDigit() }
        assertEquals(PairingText.STEPS, 3, numbered.size)
        numbered.forEachIndexed { index, line -> assertTrue(line, line.startsWith("${index + 1}. ")) }
        assertTrue(numbered[0], numbered[0].contains("pairing QR code"))
        assertTrue(numbered[0], numbered[0].contains("(today: run soos-remote phone in a terminal)"))
        assertTrue(numbered[1], numbered[1].contains(PairingText.SCAN))
        assertTrue(numbered[2], numbered[2].contains("Pair"))
        assertEquals("Scan the QR code", PairingText.SCAN)
        // The command is named once, as today's way of an action the desktop app will take over.
        val texts = listOf(
            PairingText.STEPS,
            PairingText.SCAN,
            PairingText.CAMERA_APP,
            PairingText.ADDRESS_LABEL,
            PairingText.ADDRESS_HINT,
            PairingText.CONTINUE,
            PairingText.ADDRESS_INVALID,
            PairingText.SCAN_PROMPT,
            PairingText.NOT_PAIRING_CODE,
            PairingText.CAMERA_DENIED,
            PairingText.CAMERA_FAILED,
            PairingText.CANCEL,
        )
        assertEquals(1, texts.sumOf { it.split("soos-remote").size - 1 })
        for (text in texts) {
            assertTrue(text, text.isNotBlank())
            assertTrue(text, text.all { it == '\n' || it in ' '..'~' })
        }
        assertTrue(PairingText.CAMERA_APP.contains("Open in the soos app"))
        assertTrue(PairingText.NOT_PAIRING_CODE.contains("not a soos pairing code"))
        for (text in listOf(PairingText.NOT_PAIRING_CODE, PairingText.ADDRESS_INVALID)) {
            assertTrue(text, text.endsWith("Nothing was changed."))
        }
        // A refused or failed camera leaves the typed address as the way forward.
        for (text in listOf(PairingText.CAMERA_DENIED, PairingText.CAMERA_FAILED)) {
            assertTrue(text, text.contains("type the address"))
        }
        assertEquals("pc-name.tailnet-name.ts.net", PairingText.ADDRESS_HINT)
        assertNotNull(PairingInput.fromTyped(PairingText.ADDRESS_HINT))
    }

    @Test
    fun sizePickPrefersTheLargestWithinTheCap() {
        assertEquals(
            1280 to 960,
            ScanGeometry.pick(listOf(1920 to 1080, 1280 to 720, 640 to 480, 1280 to 960, 1600 to 900)),
        )
        assertEquals(1280 to 720, ScanGeometry.pick(listOf(1600 to 900, 1280 to 720, 320 to 240)))
        assertEquals(640 to 480, ScanGeometry.pick(listOf(320 to 240, 640 to 480)))
        assertEquals(1280 to 960, ScanGeometry.pick(listOf(1280 to 960, 1281 to 960, 1280 to 961)))
        // Nothing within the cap: no frame at all (the scan fails over to the typed address).
        assertNull(ScanGeometry.pick(listOf(4000 to 3000, 1920 to 1080)))
        assertNull(ScanGeometry.pick(emptyList()))
        assertNull(ScanGeometry.pick(listOf(0 to 480, 640 to -1)))
    }

    @Test
    fun cropKeepsTheAspectRatio() {
        fun assertCrop(x: Float, y: Float, actual: Pair<Float, Float>) {
            assertEquals(x, actual.first, 0.001f)
            assertEquals(y, actual.second, 0.001f)
        }
        // A 1280 x 960 buffer shown in portrait is 3:4.
        assertCrop(1f, 1f, ScanGeometry.crop(1080, 1440, 1280, 960))
        assertCrop(1f, 1.3333f, ScanGeometry.crop(1080, 1080, 1280, 960))
        assertCrop(1.5f, 1f, ScanGeometry.crop(1080, 2160, 1280, 960))
        for (bad in listOf(
            ScanGeometry.crop(0, 10, 1280, 960),
            ScanGeometry.crop(10, 0, 1280, 960),
            ScanGeometry.crop(10, 10, 0, 960),
            ScanGeometry.crop(10, 10, 1280, -1),
        )) {
            assertCrop(1f, 1f, bad)
        }
    }

    @Test
    fun viewfinderIsACentredSquareOfTwoThirdsOfTheShorterSide() {
        // Portrait phone, landscape phone, the near-square inner screen of a foldable.
        for ((width, height) in listOf(1080 to 2000, 2000 to 1080, 2208 to 1840, 1840 to 2208, 300 to 300)) {
            val box = ScanGeometry.viewfinder(width, height)!!
            assertEquals("$width x $height", minOf(width, height) * 2 / 3, box.side)
            assertTrue("$width x $height", box.left - (width - box.right) in -1..1)
            assertTrue("$width x $height", box.top - (height - box.bottom) in -1..1)
            assertTrue(box.left > 0 && box.top > 0 && box.right < width && box.bottom < height)
            assertTrue("rounded, not a circle", box.radius in 1 until box.side / 4)
            // The hint sits in the middle of the band below the square.
            assertEquals(box.bottom + (height - box.bottom) / 2, box.hintCentre)
            assertTrue(box.hintCentre in box.bottom until height)
        }
        assertEquals(ScanGeometry.Viewfinder(180, 580, 720, 45, 1590), ScanGeometry.viewfinder(1080, 1880))
        assertEquals(ScanGeometry.Viewfinder(580, 180, 720, 45, 990), ScanGeometry.viewfinder(1880, 1080))
        // Nothing to draw on an empty, a degenerate or an absurd view.
        for ((width, height) in listOf(0 to 100, 100 to 0, -5 to 100, 1 to 100, 100 to 1, 20_000 to 100, 100 to 20_000)) {
            assertNull("$width x $height", ScanGeometry.viewfinder(width, height))
        }
    }

    @Test
    fun hintSizeFitsTheWidthAndTheBandBelowTheSquare() {
        // Room enough: the preferred size.
        assertEquals(48f, ScanGeometry.hintSize(48f, 600f, 1080, 400), 0.001f)
        // Too wide: shrunk to 90 % of the view width.
        assertEquals(24f, ScanGeometry.hintSize(48f, 1800f, 1000, 400), 0.001f)
        // A low band (a landscape view): at most 60 % of it.
        assertEquals(30f, ScanGeometry.hintSize(48f, 600f, 2000, 50), 0.001f)
        // No room or nothing to measure: nothing drawn.
        for (size in listOf(
            ScanGeometry.hintSize(48f, 600f, 1080, 0),
            ScanGeometry.hintSize(48f, 600f, 0, 400),
            ScanGeometry.hintSize(48f, 0f, 1080, 400),
            ScanGeometry.hintSize(0f, 600f, 1080, 400),
            ScanGeometry.hintSize(Float.NaN, 600f, 1080, 400),
        )) {
            assertEquals(0f, size, 0f)
        }
    }

    @Test
    fun scanHintIsOneShortLine() {
        assertEquals("Point the camera at the pairing QR code", PairingText.SCAN_PROMPT)
        assertFalse(PairingText.SCAN_PROMPT.contains('\n'))
        assertTrue(PairingText.SCAN_PROMPT.length <= 40)
    }

    /**
     * A camera-like luma frame: mid-grey with [matrix] drawn at ([left], [top]), dark on light
     * or, [inverted], light on dark.
     */
    private fun frame(
        matrix: BitMatrix,
        width: Int,
        height: Int,
        left: Int,
        top: Int,
        inverted: Boolean = false,
    ): ByteArray {
        val luma = ByteArray(width * height) { 0x80.toByte() }
        for (y in 0 until matrix.height) {
            for (x in 0 until matrix.width) {
                luma[(top + y) * width + left + x] = (if (matrix[x, y] != inverted) 0x10 else 0xF0).toByte()
            }
        }
        return luma
    }

    @Test
    fun decodesAQrCodeFrame() {
        val text = "$origin/#enroll=$code"
        val matrix = QRCodeWriter().encode(text, BarcodeFormat.QR_CODE, 240, 240)
        assertEquals(text, QrFrame.decode(frame(matrix, 240, 240, 0, 0), 240, 240))
        val decoded = QrFrame.decode(frame(matrix, 640, 480, 150, 100), 640, 480)
        assertEquals(text, decoded)
        assertTarget(code, decoded!!)
    }

    @Test
    fun decodesALightOnDarkQrCodeFrame() {
        // `soos-remote phone` draws the code with the terminal's own colours: on a light
        // background it is light on dark.
        val text = "$origin/#enroll=$code"
        val matrix = QRCodeWriter().encode(text, BarcodeFormat.QR_CODE, 240, 240)
        assertEquals(text, QrFrame.decode(frame(matrix, 240, 240, 0, 0, inverted = true), 240, 240))
        val decoded = QrFrame.decode(frame(matrix, 640, 480, 150, 100, inverted = true), 640, 480)
        assertEquals(text, decoded)
        assertTarget(code, decoded!!)
    }

    @Test
    fun scanHandOffIsTakenOnce() {
        ScanHandOff.put(null)
        assertNull(ScanHandOff.take())
        ScanHandOff.put("$origin/#enroll=$code")
        assertEquals("$origin/#enroll=$code", ScanHandOff.take())
        assertNull(ScanHandOff.take())
        ScanHandOff.put("first")
        ScanHandOff.put("second")
        assertEquals("second", ScanHandOff.take())
        ScanHandOff.put("stale")
        ScanHandOff.put(null)
        assertNull(ScanHandOff.take())
    }

    @Test
    fun ignoresOtherBarcodesNoiseAndBadSizes() {
        val barcode = Code128Writer().encode("SOOS-12345", BarcodeFormat.CODE_128, 300, 80)
        assertNull(QrFrame.decode(frame(barcode, 640, 480, 100, 200), 640, 480))
        assertNull(QrFrame.decode(ByteArray(640 * 480) { 0xC8.toByte() }, 640, 480))
        var seed = 12345
        val noise = ByteArray(320 * 240) {
            seed = seed * 1103515245 + 12345
            (seed ushr 16).toByte()
        }
        assertNull(QrFrame.decode(noise, 320, 240))
        assertNull(QrFrame.decode(ByteArray(10), 240, 240))
        assertNull(QrFrame.decode(ByteArray(0), 0, 0))
        assertNull(QrFrame.decode(ByteArray(100), -10, -10))
    }

    @Test
    fun copiesTheLumaPlaneRowByRow() {
        // Three rows of six pixels in a plane whose rows are eight bytes apart; the last row of
        // a plane may stop after its last pixel.
        val plane = ByteArray(8 * 2 + 6) { it.toByte() }
        val out = ByteArray(18)
        assertTrue(QrFrame.copyLuma(ByteBuffer.wrap(plane), 8, 6, 3, out))
        assertArrayEquals(
            byteArrayOf(0, 1, 2, 3, 4, 5, 8, 9, 10, 11, 12, 13, 16, 17, 18, 19, 20, 21),
            out,
        )
        val packed = ByteArray(12) { (it + 1).toByte() }
        val same = ByteArray(12)
        assertTrue(QrFrame.copyLuma(ByteBuffer.wrap(packed), 4, 4, 3, same))
        assertArrayEquals(packed, same)
        // Sizes that do not fit copy nothing.
        assertFalse(QrFrame.copyLuma(ByteBuffer.wrap(plane), 8, 6, 3, ByteArray(17)))
        assertFalse(QrFrame.copyLuma(ByteBuffer.wrap(plane, 0, 21), 8, 6, 3, out))
        assertFalse(QrFrame.copyLuma(ByteBuffer.wrap(plane), 5, 6, 3, out))
        assertFalse(QrFrame.copyLuma(ByteBuffer.wrap(plane), 8, 0, 3, out))
        assertFalse(QrFrame.copyLuma(ByteBuffer.wrap(plane), 8, 6, 0, out))
        assertFalse(QrFrame.copyLuma(ByteBuffer.wrap(plane), 8, 6, -3, out))
    }
}
