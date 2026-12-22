package org.soos.remote

import java.net.URI
import java.net.URISyntaxException
import java.util.UUID

/**
 * The phone contract of the tap unlock (GitHub #684, `Docs/PROXIMITY_TAP_UNLOCK.md` section 3).
 * Pure: no Android framework call, pinned by `ProximityTapTest` and, for the UUIDs and lengths,
 * by `soos-invariants::android_tap_unlock_contract` against `crates/proximity/src`.
 */
object TapContract {
    /** `soos_proximity::TAP_CHALLENGE_CHARACTERISTIC_UUID`: write with response, MITM. */
    const val CHALLENGE_UUID = "56db3068-b0d3-4b45-96b9-1d28c70d815e"

    /** `soos_proximity::TAP_RESPONSE_CHARACTERISTIC_UUID`: read, MITM. */
    const val RESPONSE_UUID = "abb16876-2c5a-4de4-a08e-e292901e3b3e"

    /**
     * Alias of the signing key of the tap (and of pairing since #684): every use needs the
     * owner's biometric or device credential. Replaces [ProximityContract.KEY_ALIAS], which the
     * service deletes.
     */
    const val SIGNING_KEY_ALIAS = "soos-proximity-v2"

    /** `soos_proximity::CHALLENGE_LEN`. */
    const val CHALLENGE_LEN = 71

    /** `soos_proximity::RESPONSE_LEN`. */
    const val RESPONSE_LEN = 207

    /** `soos_proximity::SIGNATURE_LEN`: raw `r ‖ s`. */
    const val SIGNATURE_LEN = 64

    /** `soos_proximity::MAX_CHALLENGE_LIFETIME_MS`. */
    const val MAX_LIFETIME_MS = 5_000L

    /** `soos_proximity::CHALLENGE_MAGIC` and `RESPONSE_MAGIC`, version 1. */
    const val CHALLENGE_MAGIC = "SOOSPX"
    const val RESPONSE_MAGIC = "SOOSPR"
    const val VERSION: Byte = 1

    /** `soos_proximity::SIGNING_DOMAIN`, NUL included. */
    const val SIGNING_DOMAIN = "soos-proximity-challenge-v1\u0000"

    val CHALLENGE: UUID = UUID.fromString(CHALLENGE_UUID)
    val RESPONSE: UUID = UUID.fromString(RESPONSE_UUID)

    /** The bytes the phone signs: the domain, then the challenge as the PC wrote it. */
    fun message(challenge: TapChallenge): ByteArray = SIGNING_DOMAIN.toByteArray(Charsets.US_ASCII) + challenge.bytes()
}

/**
 * A well-formed `SOOSPX` challenge, the only value the phone ever signs. [parse] is strict, like
 * `soos_proximity::ProximityChallenge::decode`: exactly 71 bytes, the magic, version 1, a nonce
 * that is not all-zero, and `expires - issued` (unsigned) in `1..5000` ms.
 */
class TapChallenge private constructor(private val raw: ByteArray, val lifetimeMs: Long) {
    fun bytes(): ByteArray = raw.copyOf()

    fun sameBytes(other: TapChallenge): Boolean = raw.contentEquals(other.raw)

    companion object {
        private const val NONCE_START = 7
        private const val PC_ID_START = 39
        private const val ISSUED_START = 55
        private const val EXPIRES_START = 63

        fun parse(value: ByteArray): TapChallenge? {
            if (value.size != TapContract.CHALLENGE_LEN) return null
            val magic = TapContract.CHALLENGE_MAGIC.toByteArray(Charsets.US_ASCII)
            if (!magic.indices.all { value[it] == magic[it] }) return null
            if (value[magic.size] != TapContract.VERSION) return null
            if ((NONCE_START until PC_ID_START).all { value[it] == 0.toByte() }) return null
            val issued = long(value, ISSUED_START)
            val expires = long(value, EXPIRES_START)
            if (java.lang.Long.compareUnsigned(expires, issued) <= 0) return null
            val lifetime = expires - issued
            if (lifetime !in 1..TapContract.MAX_LIFETIME_MS) return null
            return TapChallenge(value.copyOf(), lifetime)
        }

        private fun long(value: ByteArray, start: Int): Long =
            (start until start + 8).fold(0L) { acc, i -> (acc shl 8) or (value[i].toLong() and 0xff) }
    }
}

/** The 207-byte `SOOSPR` answer of `soos_proximity::TapResponse`. */
object TapAnswer {
    fun encode(challenge: TapChallenge, publicPoint: ByteArray, rawSignature: ByteArray): ByteArray {
        require(publicPoint.size == Sec1.POINT_LENGTH && publicPoint[0] == 0x04.toByte()) { "not a P-256 point" }
        require(rawSignature.size == TapContract.SIGNATURE_LEN) { "not a raw P-256 signature" }
        val out = TapContract.RESPONSE_MAGIC.toByteArray(Charsets.US_ASCII) +
            byteArrayOf(TapContract.VERSION) + challenge.bytes() + publicPoint + rawSignature
        check(out.size == TapContract.RESPONSE_LEN)
        return out
    }
}

/**
 * The raw `r ‖ s` form of a DER ECDSA P-256 signature (what the Keystore returns). Strict:
 * one SEQUENCE of two positive, minimally encoded INTEGERs of at most 32 bytes, short-form
 * lengths, nothing after; anything else throws.
 */
object DerSignature {
    private const val HALF = 32

    fun toRaw(der: ByteArray): ByteArray {
        require(der.size >= 8 && der[0] == 0x30.toByte()) { "not a DER sequence" }
        require(der[1].toInt() and 0xff == der.size - 2) { "bad sequence length" }
        val (r, next) = integer(der, 2)
        val (s, end) = integer(der, next)
        require(end == der.size) { "trailing bytes" }
        return pad(r) + pad(s)
    }

    private fun integer(der: ByteArray, at: Int): Pair<ByteArray, Int> {
        require(at + 2 <= der.size && der[at] == 0x02.toByte()) { "not a DER integer" }
        val length = der[at + 1].toInt() and 0xff
        require(length in 1..HALF + 1 && at + 2 + length <= der.size) { "bad integer length" }
        val value = der.copyOfRange(at + 2, at + 2 + length)
        require(value[0] >= 0) { "negative integer" }
        if (value.size > 1 && value[0] == 0.toByte()) require(value[1] < 0) { "not minimal" }
        val magnitude = if (value[0] == 0.toByte() && value.size > 1) value.copyOfRange(1, value.size) else value
        require(magnitude.size <= HALF) { "integer too long" }
        require(magnitude.any { it != 0.toByte() }) { "zero integer" }
        return magnitude to at + 2 + length
    }

    private fun pad(value: ByteArray): ByteArray = ByteArray(HALF - value.size) + value
}

/** The name in "Unlock <PC name>?": the first label of the paired origin's host, else "your PC". */
object TapLabel {
    const val FALLBACK = "your PC"
    private val LABEL = Regex("^[A-Za-z0-9](?:[A-Za-z0-9-]{0,61}[A-Za-z0-9])?$")

    fun pcName(origin: String?): String {
        val host = try {
            origin?.let { URI(it).host }
        } catch (_: URISyntaxException) {
            null
        }
        val label = host?.substringBefore('.') ?: return FALLBACK
        return if (LABEL.matches(label)) label else FALLBACK
    }

    fun title(origin: String?): String = "Unlock ${pcName(origin)}?"
}

/** A challenge the phone holds: alive until [expiresAt] on the phone's monotonic clock. */
class TapLive internal constructor(
    val challenge: TapChallenge,
    val source: Any,
    val expiresAt: Long,
    internal val owner: TapExchange,
)

enum class TapWrite { ACCEPTED, PREPARED, REFUSED }

/**
 * The tap exchange of the GATT server, one per process. Clock: the phone's monotonic time in ms;
 * [source] is the writing central (compared with `equals`, never logged).
 *
 * - A write of a well-formed challenge makes it the live one (it replaces the previous one) for
 *   its own lifetime, counted from the phone's receipt; anything else is refused and changes
 *   nothing. A long (prepared) write is buffered per central, in order, at most 71 bytes.
 * - [answer] stores one encoded answer for a challenge of this exchange that is still alive.
 * - A read at offset 0 by the central that wrote the signed challenge hands the stored answer
 *   out once (later offsets of the same read come from that copy) and reads empty afterwards;
 *   any other central reads empty and leaves it in place; everything expires with its challenge.
 */
class TapExchange {
    private var live: TapLive? = null
    private var pending: Triple<Any, ByteArray, Long>? = null
    private var serving: Triple<Any, ByteArray, Long>? = null
    private var prepared: Pair<Any, ByteArray>? = null

    @Synchronized
    fun write(source: Any, offset: Int, value: ByteArray, preparedWrite: Boolean, now: Long): TapWrite {
        if (preparedWrite) {
            val buffer = prepared?.takeIf { it.first == source }?.second ?: ByteArray(0)
            if (offset != buffer.size || buffer.size + value.size > TapContract.CHALLENGE_LEN) {
                prepared = null
                return TapWrite.REFUSED
            }
            prepared = source to buffer + value
            return TapWrite.PREPARED
        }
        if (offset != 0) return TapWrite.REFUSED
        val challenge = TapChallenge.parse(value) ?: return TapWrite.REFUSED
        live = TapLive(challenge, source, now + challenge.lifetimeMs, this)
        return TapWrite.ACCEPTED
    }

    @Synchronized
    fun execute(source: Any, execute: Boolean, now: Long): TapWrite {
        val buffer = prepared?.takeIf { it.first == source }?.second
        prepared = null
        if (!execute || buffer == null) return TapWrite.REFUSED
        return write(source, 0, buffer, false, now)
    }

    /** The live challenge, or `null` once it expired (it is then forgotten). */
    @Synchronized
    fun live(now: Long): TapLive? {
        val current = live ?: return null
        if (now >= current.expiresAt) {
            live = null
            return null
        }
        return current
    }

    /**
     * Stores the answer to [signed] when it is still alive; `false` (nothing stored) once it
     * expired or for a value this exchange never held.
     */
    @Synchronized
    fun answer(signed: TapLive, publicPoint: ByteArray, rawSignature: ByteArray, now: Long): Boolean {
        if (signed.owner !== this || now >= signed.expiresAt) return false
        pending = Triple(signed.source, TapAnswer.encode(signed.challenge, publicPoint, rawSignature), signed.expiresAt)
        return true
    }

    /** The response characteristic read at [offset]; `null` for an invalid offset. */
    @Synchronized
    fun read(source: Any, offset: Int, now: Long): ByteArray? {
        if (offset == 0) {
            if (pending?.let { now >= it.third } == true) pending = null
            val answer = pending?.takeIf { it.first == source }
            if (answer != null) pending = null
            serving = answer
            return answer?.second?.copyOf() ?: ByteArray(0)
        }
        val current = serving?.takeIf { it.first == source && now < it.third } ?: return null
        return ProximityContract.readSlice(current.second, offset)
    }

    /** Forgets everything (the service stopped). */
    @Synchronized
    fun clear() {
        live = null
        pending = null
        serving = null
        prepared = null
    }
}
