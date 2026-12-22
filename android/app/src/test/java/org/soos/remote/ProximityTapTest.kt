package org.soos.remote

import java.math.BigInteger
import java.security.KeyFactory
import java.security.KeyPairGenerator
import java.security.Signature
import java.security.spec.ECGenParameterSpec
import java.security.spec.X509EncodedKeySpec
import java.util.UUID
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * The pure parts of the tap unlock on the phone (GitHub #684, spec
 * AI/architect_spec_android_tap_unlock.md §3, matrix PTA1–PTA4). No Android framework.
 *
 * The shared vector [RESPONSE_HEX] is byte-equal to the one of
 * `crates/daemon/tests/it/proximity_tap_phone_vector_tests.rs`, which decodes it with
 * `soos_proximity::TapResponse` and verifies it with the daemon's `P256Verifier` (PTA5).
 */
class ProximityTapTest {
    private fun hex(text: String): ByteArray = text.chunked(2).map { it.toInt(16).toByte() }.toByteArray()

    private fun challenge(lifetime: Long = 5_000, nonce: Int = 1, issued: Long = 1_766_000_000_000): ByteArray {
        val out = ByteArray(71)
        "SOOSPX".toByteArray().copyInto(out)
        out[6] = 1
        for (i in 0 until 32) out[7 + i] = (nonce + i).toByte()
        for (i in 0 until 16) out[39 + i] = (0xA0 + i).toByte()
        val expires = issued + lifetime
        for (i in 0 until 8) {
            out[55 + i] = (issued ushr (56 - 8 * i)).toByte()
            out[63 + i] = (expires ushr (56 - 8 * i)).toByte()
        }
        return out
    }

    private fun parsed(lifetime: Long = 5_000, nonce: Int = 1) = TapChallenge.parse(challenge(lifetime, nonce))!!

    private val point = hex(POINT_HEX)
    private val raw = ByteArray(64) { (it + 1).toByte() }

    // ---- PTA1: contract constants ------------------------------------------------------

    @Test
    fun contractMatchesTheRustCrate() {
        assertEquals("56db3068-b0d3-4b45-96b9-1d28c70d815e", TapContract.CHALLENGE_UUID)
        assertEquals("abb16876-2c5a-4de4-a08e-e292901e3b3e", TapContract.RESPONSE_UUID)
        assertEquals(UUID.fromString(TapContract.CHALLENGE_UUID), TapContract.CHALLENGE)
        assertEquals(TapContract.RESPONSE_UUID, TapContract.RESPONSE.toString())
        assertEquals(TapContract.CHALLENGE_UUID, TapContract.CHALLENGE.toString())
        assertEquals("soos-proximity-v2", TapContract.SIGNING_KEY_ALIAS)
        assertTrue(TapContract.SIGNING_KEY_ALIAS != ProximityContract.KEY_ALIAS)
        assertEquals(71, TapContract.CHALLENGE_LEN)
        assertEquals(207, TapContract.RESPONSE_LEN)
        assertEquals(64, TapContract.SIGNATURE_LEN)
        assertEquals(5_000L, TapContract.MAX_LIFETIME_MS)
        assertEquals(28, TapContract.SIGNING_DOMAIN.length)
        assertEquals(0, TapContract.SIGNING_DOMAIN.last().code)
    }

    // ---- PTA2: strict challenge parser ---------------------------------------------------

    @Test
    fun onlyAWellFormedChallengeParses() {
        val good = challenge()
        val parsed = TapChallenge.parse(good)
        assertNotNull(parsed)
        assertArrayEquals(good, parsed!!.bytes())
        assertEquals(5_000L, parsed.lifetimeMs)
        assertEquals(1L, TapChallenge.parse(challenge(lifetime = 1))!!.lifetimeMs)
        // The parser keeps its own copy.
        good[10] = 99
        assertFalse(parsed.bytes().contentEquals(good))
    }

    @Test
    fun everyMalformedChallengeIsRefused() {
        assertNull(TapChallenge.parse(ByteArray(0)))
        assertNull(TapChallenge.parse(challenge().copyOf(70)))
        assertNull(TapChallenge.parse(challenge().copyOf(72)))
        assertNull(TapChallenge.parse(challenge().also { it[0] = 'X'.code.toByte() }))
        assertNull(TapChallenge.parse(challenge().also { it[5] = 'R'.code.toByte() }))
        assertNull(TapChallenge.parse(challenge().also { it[6] = 2 }))
        assertNull(TapChallenge.parse(challenge().also { it[6] = 0 }))
        // All-zero nonce.
        assertNull(TapChallenge.parse(challenge().also { b -> for (i in 7 until 39) b[i] = 0 }))
        // Lifetime 0, negative, over 5 s.
        assertNull(TapChallenge.parse(challenge(lifetime = 0)))
        assertNull(TapChallenge.parse(challenge(lifetime = -1)))
        assertNull(TapChallenge.parse(challenge(lifetime = 5_001)))
        // Unsigned order: issued near 2^64 and expires wrapped past zero.
        assertNull(TapChallenge.parse(challenge(lifetime = 10, issued = -5)))
        // A 207-byte answer is not a challenge.
        assertNull(TapChallenge.parse(hex(RESPONSE_HEX)))
    }

    // ---- PTA3: DER to raw, answer encoding, shared vector ----------------------------------

    @Test
    fun derSignatureBecomesRawRS() {
        assertArrayEquals(hex(RAW_HEX), DerSignature.toRaw(hex(DER_HEX)))
        // A leading 0x00 pad is stripped and short integers are left-padded.
        val r = ByteArray(32) { 0x80.toByte() }
        val s = byteArrayOf(0x05)
        val der = byteArrayOf(0x30, (2 + 33 + 2 + 1).toByte(), 0x02, 33, 0x00) + r + byteArrayOf(0x02, 1) + s
        assertArrayEquals(r + ByteArray(31) + s, DerSignature.toRaw(der))
    }

    @Test
    fun malformedDerIsRefused() {
        val good = hex(DER_HEX)
        for (bad in listOf(
            ByteArray(0),
            good.copyOf(good.size - 1),
            good + byteArrayOf(0),
            good.copyOf().also { it[0] = 0x31 },
            good.copyOf().also { it[1] = (good.size - 1).toByte() },
            good.copyOf().also { it[2] = 0x03 },
            // Negative r.
            byteArrayOf(0x30, 6, 0x02, 1, 0x80.toByte(), 0x02, 1, 1),
            // Non-minimal r.
            byteArrayOf(0x30, 7, 0x02, 2, 0x00, 0x01, 0x02, 1, 1),
            // Zero s.
            byteArrayOf(0x30, 6, 0x02, 1, 1, 0x02, 1, 0),
            // 33-byte magnitude.
            byteArrayOf(0x30, 38, 0x02, 33) + ByteArray(33) { 1 } + byteArrayOf(0x02, 1, 1),
        )) {
            assertThrows(IllegalArgumentException::class.java) { DerSignature.toRaw(bad) }
        }
    }

    @Test
    fun sharedVectorEncodesAndVerifies() {
        val challenge = TapChallenge.parse(hex(CHALLENGE_HEX))!!
        val answer = TapAnswer.encode(challenge, hex(POINT_HEX), DerSignature.toRaw(hex(DER_HEX)))
        assertArrayEquals(hex(RESPONSE_HEX), answer)
        assertEquals(207, answer.size)
        // The JVM verifies the vector's DER signature over domain || challenge with its key.
        val key = KeyFactory.getInstance("EC").generatePublic(X509EncodedKeySpec(hex(SPKI_HEX)))
        val verifier = Signature.getInstance("SHA256withECDSA")
        verifier.initVerify(key)
        verifier.update(TapContract.message(challenge))
        assertTrue(verifier.verify(hex(DER_HEX)))
        assertArrayEquals(hex(POINT_HEX), Sec1.uncompressedPoint(hex(SPKI_HEX)))
    }

    @Test
    fun freshKeySignatureRoundTripsThroughRaw() {
        val generator = KeyPairGenerator.getInstance("EC")
        generator.initialize(ECGenParameterSpec("secp256r1"))
        repeat(16) {
            val pair = generator.generateKeyPair()
            val signer = Signature.getInstance("SHA256withECDSA")
            signer.initSign(pair.private)
            val challenge = parsed(nonce = it + 1)
            signer.update(TapContract.message(challenge))
            val der = signer.sign()
            val rawSig = DerSignature.toRaw(der)
            val answer = TapAnswer.encode(challenge, Sec1.uncompressedPoint(pair.public.encoded), rawSig)
            // Rebuild a DER from r || s and verify: the raw form loses nothing.
            val rebuilt = toDer(rawSig)
            val verifier = Signature.getInstance("SHA256withECDSA")
            verifier.initVerify(pair.public)
            verifier.update(TapContract.message(challenge))
            assertTrue(verifier.verify(rebuilt))
            assertArrayEquals(challenge.bytes(), answer.copyOfRange(7, 78))
            assertArrayEquals(rawSig, answer.copyOfRange(143, 207))
        }
    }

    @Test
    fun answerEncodingRefusesBadInputs() {
        val challenge = parsed()
        assertThrows(IllegalArgumentException::class.java) { TapAnswer.encode(challenge, point.copyOf(64), raw) }
        assertThrows(IllegalArgumentException::class.java) {
            TapAnswer.encode(challenge, point.copyOf().also { it[0] = 0x02 }, raw)
        }
        assertThrows(IllegalArgumentException::class.java) { TapAnswer.encode(challenge, point, raw.copyOf(63)) }
        val answer = TapAnswer.encode(challenge, point, raw)
        assertArrayEquals("SOOSPR".toByteArray(), answer.copyOfRange(0, 6))
        assertEquals(1.toByte(), answer[6])
        assertArrayEquals(point, answer.copyOfRange(78, 143))
    }

    @Test
    fun pcNameIsTheFirstHostLabelOrAFallback() {
        assertEquals("mypc", TapLabel.pcName("https://mypc.tail1234.ts.net"))
        assertEquals("desk-1", TapLabel.pcName("https://desk-1.example.org:8443/x"))
        assertEquals(TapLabel.FALLBACK, TapLabel.pcName(null))
        assertEquals(TapLabel.FALLBACK, TapLabel.pcName(""))
        assertEquals(TapLabel.FALLBACK, TapLabel.pcName("not a url"))
        assertEquals(TapLabel.FALLBACK, TapLabel.pcName("https://-bad.example"))
        assertEquals(TapLabel.FALLBACK, TapLabel.pcName("https://" + "a".repeat(64) + ".example"))
        assertEquals("Unlock mypc?", TapLabel.title("https://mypc.tail1234.ts.net"))
        assertEquals("Unlock your PC?", TapLabel.title(null))
    }

    // ---- PTA4: lifetime, replacement and one-read state machine ----------------------------

    @Test
    fun aChallengeLivesForItsOwnLifetimeFromReceipt() {
        val exchange = TapExchange()
        val pc = Any()
        assertNull(exchange.live(0))
        assertEquals(TapWrite.ACCEPTED, exchange.write(pc, 0, challenge(lifetime = 3_000), false, 1_000))
        val live = exchange.live(1_000)!!
        assertEquals(4_000L, live.expiresAt)
        assertEquals(pc, live.source)
        assertNotNull(exchange.live(3_999))
        assertNull(exchange.live(4_000))
        assertNull("an expired challenge is forgotten", exchange.live(1_000))
    }

    @Test
    fun aNewChallengeReplacesTheOldOneAndMalformedWritesChangeNothing() {
        val exchange = TapExchange()
        val pc = Any()
        exchange.write(pc, 0, challenge(nonce = 1), false, 0)
        exchange.write(pc, 0, challenge(nonce = 9, lifetime = 2_000), false, 1_000)
        val live = exchange.live(1_000)!!
        assertArrayEquals(challenge(nonce = 9, lifetime = 2_000), live.challenge.bytes())
        assertEquals(3_000L, live.expiresAt)
        assertEquals(TapWrite.REFUSED, exchange.write(pc, 0, ByteArray(71), false, 1_500))
        assertEquals(TapWrite.REFUSED, exchange.write(pc, 1, challenge(nonce = 3), false, 1_500))
        assertEquals(TapWrite.REFUSED, exchange.write(pc, 0, challenge(lifetime = 6_000), false, 1_500))
        assertArrayEquals(challenge(nonce = 9, lifetime = 2_000), exchange.live(1_500)!!.challenge.bytes())
    }

    @Test
    fun aLongWriteIsBufferedInOrderPerCentral() {
        val exchange = TapExchange()
        val pc = Any()
        val other = Any()
        val value = challenge(nonce = 5)
        assertEquals(TapWrite.PREPARED, exchange.write(pc, 0, value.copyOfRange(0, 20), true, 0))
        assertEquals(TapWrite.PREPARED, exchange.write(pc, 20, value.copyOfRange(20, 71), true, 0))
        assertEquals(TapWrite.ACCEPTED, exchange.execute(pc, true, 10))
        assertArrayEquals(value, exchange.live(10)!!.challenge.bytes())
        // Out of order, too long, another central, cancelled: refused, nothing live changes.
        assertEquals(TapWrite.REFUSED, exchange.write(pc, 5, value.copyOfRange(0, 20), true, 20))
        exchange.write(pc, 0, value.copyOfRange(0, 60), true, 20)
        assertEquals(TapWrite.REFUSED, exchange.write(pc, 60, ByteArray(12), true, 20))
        assertEquals(TapWrite.REFUSED, exchange.execute(pc, true, 20))
        exchange.write(pc, 0, value.copyOfRange(0, 71), true, 20)
        assertEquals(TapWrite.REFUSED, exchange.execute(other, true, 20))
        exchange.write(pc, 0, challenge(nonce = 7), true, 20)
        assertEquals(TapWrite.REFUSED, exchange.execute(pc, false, 20))
        assertEquals(TapWrite.REFUSED, exchange.execute(pc, true, 20))
        assertArrayEquals(value, exchange.live(20)!!.challenge.bytes())
    }

    @Test
    fun theResponseReadsEmptyWithoutAnAnswer() {
        val exchange = TapExchange()
        val pc = Any()
        assertArrayEquals(ByteArray(0), exchange.read(pc, 0, 0))
        exchange.write(pc, 0, challenge(), false, 0)
        assertArrayEquals("a challenge alone is never answered", ByteArray(0), exchange.read(pc, 0, 1))
        assertNull(exchange.read(pc, 5, 1))
    }

    @Test
    fun anAnswerIsServedForExactlyOneRead() {
        val exchange = TapExchange()
        val pc = Any()
        exchange.write(pc, 0, challenge(), false, 0)
        val live = exchange.live(100)!!
        assertTrue(exchange.answer(live, point, raw, 200))
        val first = exchange.read(pc, 0, 300)!!
        assertEquals(207, first.size)
        assertArrayEquals(TapAnswer.encode(live.challenge, point, raw), first)
        // The rest of the same (long) read by offset, then nothing more.
        assertArrayEquals(first.copyOfRange(22, 207), exchange.read(pc, 22, 300))
        assertNull("another central gets no slice", exchange.read(Any(), 22, 300))
        assertArrayEquals(ByteArray(0), exchange.read(pc, 0, 301))
        assertNull(exchange.read(pc, 22, 301))
    }

    @Test
    fun onlyTheCentralThatWroteTheChallengeTakesTheAnswer() {
        val exchange = TapExchange()
        val pc = Any()
        val other = Any()
        exchange.write(pc, 0, challenge(), false, 0)
        assertTrue(exchange.answer(exchange.live(0)!!, point, raw, 10))
        assertArrayEquals("another central reads empty", ByteArray(0), exchange.read(other, 0, 20))
        assertNull(exchange.read(other, 22, 20))
        assertEquals("the answer is still there for its central", 207, exchange.read(pc, 0, 30)!!.size)
        assertArrayEquals(ByteArray(0), exchange.read(pc, 0, 31))
    }

    @Test
    fun anAnswerExpiresWithItsChallenge() {
        val exchange = TapExchange()
        val pc = Any()
        exchange.write(pc, 0, challenge(lifetime = 1_000), false, 0)
        val live = exchange.live(0)!!
        assertFalse("too late to sign", exchange.answer(live, point, raw, 1_000))
        exchange.write(pc, 0, challenge(lifetime = 1_000, nonce = 2), false, 2_000)
        val second = exchange.live(2_000)!!
        assertTrue(exchange.answer(second, point, raw, 2_500))
        assertArrayEquals("expired answers are never served", ByteArray(0), exchange.read(pc, 0, 3_000))
    }

    @Test
    fun anAnswerSurvivesANewerChallengeButNeverAForeignLive() {
        val exchange = TapExchange()
        val pc = Any()
        exchange.write(pc, 0, challenge(nonce = 1), false, 0)
        val first = exchange.live(0)!!
        exchange.write(pc, 0, challenge(nonce = 2), false, 2_000)
        // The PC keeps up to four challenges open: an answer to the older live one still counts.
        assertTrue(exchange.answer(first, point, raw, 2_100))
        assertArrayEquals(TapAnswer.encode(first.challenge, point, raw), exchange.read(pc, 0, 2_200))
        // A TapLive from another exchange is refused.
        val foreign = TapExchange().apply { write(pc, 0, challenge(nonce = 3), false, 0) }
        foreign.write(pc, 0, challenge(nonce = 4), false, 0)
        foreign.write(pc, 0, challenge(nonce = 5), false, 0)
        assertFalse(exchange.answer(foreign.live(0)!!, point, raw, 2_300))
    }

    @Test
    fun clearForgetsEverything() {
        val exchange = TapExchange()
        val pc = Any()
        exchange.write(pc, 0, challenge(), false, 0)
        exchange.answer(exchange.live(0)!!, point, raw, 0)
        exchange.clear()
        assertNull(exchange.live(1))
        assertArrayEquals(ByteArray(0), exchange.read(pc, 0, 1))
    }

    private fun toDer(rawSig: ByteArray): ByteArray {
        fun int(part: ByteArray): ByteArray {
            val bytes = BigInteger(1, part).toByteArray()
            return byteArrayOf(0x02, bytes.size.toByte()) + bytes
        }
        val body = int(rawSig.copyOfRange(0, 32)) + int(rawSig.copyOfRange(32, 64))
        return byteArrayOf(0x30, body.size.toByte()) + body
    }

    companion object {
        const val CHALLENGE_HEX = "534f4f535058010102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f20" +
            "a0a1a2a3a4a5a6a7a8a9aaabacadaeaf0000019b2dcd7c000000019b2dcd8f88"
        const val SPKI_HEX = "3059301306072a8648ce3d020106082a8648ce3d030107034200" +
            "043e963e332ecec08d6a5cbc0ce5bed68b7f0de8c7da540bf5701a7e7077bc7019" +
            "ad43398c94df92002078bc8dc9b8107d8a836e379373ed004f8bb78862b7fbd7"
        const val POINT_HEX = "043e963e332ecec08d6a5cbc0ce5bed68b7f0de8c7da540bf5701a7e7077bc7019" +
            "ad43398c94df92002078bc8dc9b8107d8a836e379373ed004f8bb78862b7fbd7"
        const val DER_HEX = "30440220182ae12ac3d4fb9586a5f810a6ab5e8c6c2252c42c676e32936228b34b735336" +
            "0220146c8357ba696904a9bdbedbd4fa8b2afe4df142cfb3340fcf704bb1c4c0fbbe"
        const val RAW_HEX = "182ae12ac3d4fb9586a5f810a6ab5e8c6c2252c42c676e32936228b34b735336" +
            "146c8357ba696904a9bdbedbd4fa8b2afe4df142cfb3340fcf704bb1c4c0fbbe"
        const val RESPONSE_HEX = "534f4f53505201" + CHALLENGE_HEX + POINT_HEX + RAW_HEX
    }
}
