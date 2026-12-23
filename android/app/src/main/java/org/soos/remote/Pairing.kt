package org.soos.remote

import com.google.zxing.BinaryBitmap
import com.google.zxing.PlanarYUVLuminanceSource
import com.google.zxing.ReaderException
import com.google.zxing.common.HybridBinarizer
import com.google.zxing.qrcode.QRCodeReader
import java.nio.ByteBuffer

/**
 * The pure rules of the unpaired screen and of the scan screen (GitHub #899; pinned by
 * `PairingTest`). No Android class: every input is checked here before a screen acts on it.
 */

/** A PC the user may pair with: a validated origin and, from an enrollment QR code, its code. */
class PairingTarget(val origin: String, val code: String?)

object PairingInput {
    /** The longest `soos://pair` link `OriginPolicy.fromLink` accepts. */
    const val MAX_QR = 802

    /** The longest origin `OriginPolicy.parse` accepts. */
    const val MAX_TYPED = 261
    private const val MAX_CODE = 16
    private const val PAIR_SCHEME = "soos:"
    private const val HTTPS = "https://"
    private const val ENROLL = "#enroll="

    /**
     * The target of a scanned QR code, or `null`: a `soos://pair?origin=` link, a bare origin,
     * or the enrollment URL `<origin>[/]#enroll=<code>`. Printable ASCII only.
     */
    fun fromQr(text: String): PairingTarget? {
        if (text.length > MAX_QR || text.any { it < '!' || it > '~' }) return null
        if (text.startsWith(PAIR_SCHEME)) return OriginPolicy.fromLink(text)?.let { PairingTarget(it, null) }
        val hash = text.indexOf('#')
        if (hash < 0) return OriginPolicy.parse(text)?.let { PairingTarget(it, null) }
        val fragment = text.substring(hash)
        if (!fragment.startsWith(ENROLL)) return null
        val code = fragment.substring(ENROLL.length)
        if (!validCode(code)) return null
        return OriginPolicy.parse(text.substring(0, hash))?.let { PairingTarget(it, code) }
    }

    /** The origin of a typed `host.tailnet.ts.net` or `https://host.tailnet.ts.net[/]`, or `null`. */
    fun fromTyped(raw: String): String? {
        if (raw.length > 2 * MAX_TYPED) return null
        val text = raw.trim()
        return OriginPolicy.parse(if (text.contains("://")) text else HTTPS + text)
    }

    /** The enrollment code pattern of the web app: `[0-9A-Za-z-]{1,16}`. */
    fun validCode(code: String) = code.length in 1..MAX_CODE &&
        code.all { it in '0'..'9' || it in 'A'..'Z' || it in 'a'..'z' || it == '-' }
}

/**
 * The enrollment code of a scanned QR code between the Pair tap and the page the launcher opens:
 * process memory only, handed out once, within [TTL_MS].
 */
object PendingEnroll {
    const val TTL_MS = 60_000L
    private var code: String? = null
    private var putAt = 0L

    @Synchronized
    fun put(value: String?, nowMs: Long) {
        code = value?.takeIf(PairingInput::validCode)
        putAt = nowMs
    }

    /** `/#enroll=<code>` for the launching URL, or an empty string; always clears. */
    @Synchronized
    fun take(nowMs: Long): String {
        val value = code
        code = null
        return if (value != null && nowMs - putAt in 0..TTL_MS) "/#enroll=$value" else ""
    }
}

/**
 * The text of a finished scan between the scan screen and the pairing screen: process memory
 * only (it may hold an enrollment code, so it is not an activity-result extra), one take.
 */
object ScanHandOff {
    private var text: String? = null

    @Synchronized
    fun put(value: String?) {
        text = value
    }

    @Synchronized
    fun take(): String? = text.also { text = null }
}

/** Every text of the unpaired screen and of the scan screen. */
object PairingText {
    const val SCAN = "Scan the QR code"
    const val STEPS = "Pair this phone with your PC:\n" +
        "1. On your PC, show the pairing QR code (today: run soos-remote phone in a terminal).\n" +
        "2. Tap $SCAN below and point the camera at it.\n" +
        "3. Check the PC name, then tap Pair."
    const val CAMERA_APP = "You can also scan it with the phone's camera app, then tap Open in the soos app."
    const val ADDRESS_LABEL = "Or type the address of your PC:"
    const val ADDRESS_HINT = "pc-name.tailnet-name.ts.net"
    const val CONTINUE = "Continue"
    const val ADDRESS_INVALID = "This is not a PC address. Type it like $ADDRESS_HINT. Nothing was changed."
    const val SCAN_PROMPT = "Point the camera at the pairing QR code"
    const val NOT_PAIRING_CODE = "This is not a soos pairing code. Nothing was changed."
    const val CAMERA_DENIED = "The camera permission is off, so the app cannot scan. Allow it in the " +
        "Android settings (Apps, soos, Permissions), or type the address of your PC below."
    const val CAMERA_FAILED = "The camera could not start. Scan the QR code with the phone's camera " +
        "app, or type the address of your PC below."
    const val CANCEL = "Cancel"
}

/** Frame and preview sizes of the scan screen. */
object ScanGeometry {
    private const val MAX_WIDTH = 1280
    private const val MAX_HEIGHT = 960

    /** The largest size within 1280 x 960; `null` when none fits (no larger frame is ever used). */
    fun pick(sizes: List<Pair<Int, Int>>): Pair<Int, Int>? = sizes
        .filter { it.first in 1..MAX_WIDTH && it.second in 1..MAX_HEIGHT }
        .maxByOrNull { it.first * it.second }

    /**
     * The x and y scale, about the view centre, that turn the stretched portrait preview of a
     * landscape buffer into a centre crop (one factor is 1, the other at least 1).
     */
    fun crop(viewWidth: Int, viewHeight: Int, bufferWidth: Int, bufferHeight: Int): Pair<Float, Float> {
        if (viewWidth <= 0 || viewHeight <= 0 || bufferWidth <= 0 || bufferHeight <= 0) return 1f to 1f
        val x = viewWidth.toFloat() / bufferHeight
        val y = viewHeight.toFloat() / bufferWidth
        val fill = maxOf(x, y)
        return fill / x to fill / y
    }

    private const val MAX_VIEW = 16_384

    /**
     * The viewfinder of a [side] x [side] square at ([left], [top]) with corners of [radius],
     * and the vertical centre of the hint line below it, in view pixels.
     */
    data class Viewfinder(val left: Int, val top: Int, val side: Int, val radius: Int, val hintCentre: Int) {
        val right get() = left + side
        val bottom get() = top + side
    }

    /**
     * The viewfinder of a view: a square of two thirds of the shorter side, centred like the
     * preview crop, so it fits any shape (portrait, landscape, a foldable's inner screen).
     * `null` when the view is empty, too small or absurdly large. A guide only: the whole frame
     * is still decoded.
     */
    fun viewfinder(viewWidth: Int, viewHeight: Int): Viewfinder? {
        if (viewWidth !in 1..MAX_VIEW || viewHeight !in 1..MAX_VIEW) return null
        val side = minOf(viewWidth, viewHeight) * 2 / 3
        if (side < 1) return null
        val left = (viewWidth - side) / 2
        val top = (viewHeight - side) / 2
        val bottom = top + side
        return Viewfinder(left, top, side, side / 16, bottom + (viewHeight - bottom) / 2)
    }

    /**
     * The hint text size: [preferred], shrunk to 90 % of the view width (the text measures
     * [measured] at [preferred]) and to 60 % of the [band] below the square; 0 draws nothing.
     */
    fun hintSize(preferred: Float, measured: Float, viewWidth: Int, band: Int): Float {
        if (!(preferred > 0f) || !(measured > 0f) || viewWidth <= 0 || band <= 0) return 0f
        return minOf(preferred, preferred * viewWidth * 0.9f / measured, band * 0.6f)
    }
}

/** One camera frame: the luma plane only, decoded as a QR code and nothing else. */
object QrFrame {
    /** Copies [height] rows of [width] bytes out of [plane]; `false` when a size does not fit. */
    fun copyLuma(plane: ByteBuffer, rowStride: Int, width: Int, height: Int, out: ByteArray): Boolean {
        if (width <= 0 || height <= 0 || rowStride < width) return false
        val needed = rowStride.toLong() * (height - 1) + width
        if (out.size.toLong() < width.toLong() * height || plane.remaining() < needed) return false
        val source = plane.duplicate()
        val start = source.position()
        for (row in 0 until height) {
            source.position(start + row * rowStride)
            source.get(out, row * width, width)
        }
        return true
    }

    /**
     * The text of the QR code in the frame, or `null` (no code, another format, a bad size).
     * Both polarities are tried: a terminal with a light background shows the pairing code of
     * the PC light on dark, which ZXing does not read by itself.
     */
    fun decode(luma: ByteArray, width: Int, height: Int): String? {
        if (width <= 0 || height <= 0 || luma.size.toLong() < width.toLong() * height) return null
        try {
            val source = PlanarYUVLuminanceSource(luma, width, height, 0, 0, width, height, false)
            val reader = QRCodeReader()
            for (image in listOf(source, source.invert())) {
                try {
                    return reader.decode(BinaryBitmap(HybridBinarizer(image))).text
                } catch (_: ReaderException) {
                    // No QR code in this polarity.
                }
            }
        } catch (_: RuntimeException) {
            // Any other decoder failure is "no code" too.
        }
        return null
    }
}
