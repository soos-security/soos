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

    // ---- PTA4, review follow-ups of #896: a consumed answer, the link's MTU, long writes ----

    /** Writes a challenge as [pc], answers it, and returns the 207 bytes now stored for [pc]. */
    private fun answered(exchange: TapExchange, pc: Any, nonce: Int = 1): ByteArray {
        assertEquals(TapWrite.ACCEPTED, exchange.write(pc, 0, challenge(nonce = nonce), false, 0))
        val live = exchange.live(0)!!
        assertTrue(exchange.answer(live, point, raw, 0))
        return TapAnswer.encode(live.challenge, point, raw)
    }

    /** The empty value: empty at offset 0, and no later offset exists (before and after that read). */
    private fun assertReadsEmptyAtEveryOffset(exchange: TapExchange, source: Any, now: Long) {
        for (offset in 1..TapContract.RESPONSE_LEN + 1) assertNull("offset $offset", exchange.read(source, offset, now))
        assertArrayEquals(ByteArray(0), exchange.read(source, 0, now))
        for (offset in 1..TapContract.RESPONSE_LEN + 1) assertNull("offset $offset", exchange.read(source, offset, now))
    }

    @Test
    fun aConsumedAnswerReadsEmptyAtEveryOffset() {
        val exchange = TapExchange()
        val pc = Any()
        val answer = answered(exchange, pc)
        // A link at the default ATT MTU (23) carries 22 bytes a response: ten requests in all.
        for (offset in 0..198 step 22) {
            assertArrayEquals("offset $offset", answer.copyOfRange(offset, 207), exchange.read(pc, offset, 100))
            assertNull("another central gets no part", exchange.read(Any(), offset + 22, 100))
        }
        // The response at offset 198 carried the last nine bytes: the answer is consumed.
        assertReadsEmptyAtEveryOffset(exchange, pc, 100)
    }

    @Test
    fun aRequestOutsideTheLongReadConsumesTheAnswer() {
        val pc = Any()
        // Right after the read at offset 0: offset 1 (the review case), less than one response
        // later, past the end, not an offset at all.
        for (stray in listOf(1, 21, 208, -1, Int.MAX_VALUE, Int.MIN_VALUE)) {
            val exchange = TapExchange()
            answered(exchange, pc)
            assertEquals(207, exchange.read(pc, 0, 100)!!.size)
            assertNull("offset $stray", exchange.read(pc, stray, 100))
            assertReadsEmptyAtEveryOffset(exchange, pc, 100)
        }
        // After the second part: the same offset again, an earlier one, less than one response later.
        for (stray in listOf(22, 1, 23, 43)) {
            val exchange = TapExchange()
            val answer = answered(exchange, pc)
            exchange.read(pc, 0, 100)
            assertArrayEquals(answer.copyOfRange(22, 207), exchange.read(pc, 22, 100))
            assertNull("offset $stray", exchange.read(pc, stray, 100))
            assertReadsEmptyAtEveryOffset(exchange, pc, 100)
        }
        // The challenge expires in the middle of the read: the copy is dropped, not only hidden.
        val exchange = TapExchange()
        answered(exchange, pc)
        exchange.read(pc, 0, 100)
        assertNull(exchange.read(pc, 22, 5_000))
        assertReadsEmptyAtEveryOffset(exchange, pc, 100)
    }

    @Test
    fun anotherCentralsReadLeavesTheLongReadAlone() {
        val exchange = TapExchange()
        val pc = Any()
        val other = Any()
        val answer = answered(exchange, pc)
        assertArrayEquals(answer, exchange.read(pc, 0, 100))
        assertArrayEquals(ByteArray(0), exchange.read(other, 0, 100))
        assertNull(exchange.read(other, 22, 100))
        assertArrayEquals(answer.copyOfRange(22, 207), exchange.read(pc, 22, 100))
        // The central that starts over ends its own long read.
        assertArrayEquals(ByteArray(0), exchange.read(pc, 0, 100))
        assertReadsEmptyAtEveryOffset(exchange, pc, 100)
    }

    @Test
    fun aLongReadWithLargerStepsStillCompletes() {
        // A link whose larger MTU the phone was never told: the steps are longer than 22 bytes.
        val exchange = TapExchange()
        val pc = Any()
        val answer = answered(exchange, pc)
        assertArrayEquals(answer, exchange.read(pc, 0, 100))
        assertArrayEquals(answer.copyOfRange(100, 207), exchange.read(pc, 100, 100))
        assertArrayEquals(answer.copyOfRange(200, 207), exchange.read(pc, 200, 100))
        assertReadsEmptyAtEveryOffset(exchange, pc, 100)
    }

    @Test
    fun anAnswerThatFitsOneResponseIsConsumedByThatRead() {
        val pc = Any()
        // 517 is what BlueZ asks for; at 209 a response carries 208 bytes, one more than the answer.
        for (mtu in listOf(517, 209, 100_000)) {
            val exchange = TapExchange()
            exchange.mtu(pc, mtu)
            val answer = answered(exchange, pc)
            assertArrayEquals(answer, exchange.read(pc, 0, 100))
            assertReadsEmptyAtEveryOffset(exchange, pc, 100)
        }
        // At 208 the answer fills the response exactly, so the central asks once more, at the end.
        val exchange = TapExchange()
        exchange.mtu(pc, 208)
        val answer = answered(exchange, pc)
        assertArrayEquals(answer, exchange.read(pc, 0, 100))
        assertArrayEquals(ByteArray(0), exchange.read(pc, 207, 100))
        assertReadsEmptyAtEveryOffset(exchange, pc, 100)
    }

    @Test
    fun theStepOfALongReadFollowsTheReportedMtuOfThatLink() {
        val pc = Any()
        val exchange = TapExchange()
        exchange.mtu(pc, 101)
        var answer = answered(exchange, pc)
        assertArrayEquals(answer, exchange.read(pc, 0, 100))
        assertArrayEquals(answer.copyOfRange(100, 207), exchange.read(pc, 100, 100))
        assertArrayEquals(answer.copyOfRange(200, 207), exchange.read(pc, 200, 100))
        assertReadsEmptyAtEveryOffset(exchange, pc, 100)
        // A request closer than one response of that link is not the next part.
        answered(exchange, pc, nonce = 2)
        exchange.read(pc, 0, 100)
        assertNull(exchange.read(pc, 99, 100))
        assertReadsEmptyAtEveryOffset(exchange, pc, 100)
        // The MTU of another central, or a value under the ATT minimum, leaves the default step.
        val fresh = TapExchange()
        fresh.mtu(Any(), 517)
        fresh.mtu(pc, 5)
        answer = answered(fresh, pc)
        fresh.read(pc, 0, 100)
        assertArrayEquals(answer.copyOfRange(22, 207), fresh.read(pc, 22, 100))
    }

    @Test
    fun aLinkChangeEndsTheLongReadTheLongWriteAndTheMtuOfThatCentral() {
        val exchange = TapExchange()
        val pc = Any()
        val other = Any()
        exchange.mtu(pc, 517)
        exchange.mtu(other, 517)
        // The MTU: a new link starts at the default, so the read is long again.
        exchange.link(pc)
        var answer = answered(exchange, pc)
        exchange.read(pc, 0, 100)
        assertArrayEquals(answer.copyOfRange(22, 207), exchange.read(pc, 22, 100))
        // The long read: another central's link changes nothing, its own link ends it.
        exchange.link(other)
        assertArrayEquals(answer.copyOfRange(44, 207), exchange.read(pc, 44, 100))
        exchange.link(pc)
        assertReadsEmptyAtEveryOffset(exchange, pc, 100)
        // The long write: the parts written over the old link are dropped.
        val value = challenge(nonce = 6)
        exchange.write(pc, 0, value.copyOfRange(0, 20), true, 200)
        exchange.write(other, 0, value.copyOfRange(0, 20), true, 200)
        exchange.link(pc)
        assertEquals(TapWrite.REFUSED, exchange.write(pc, 20, value.copyOfRange(20, 71), true, 200))
        assertEquals(TapWrite.PREPARED, exchange.write(other, 20, value.copyOfRange(20, 71), true, 200))
        // An answer nobody read yet stays for its central: the PC may come back in time.
        answer = answered(exchange, pc, nonce = 3)
        exchange.link(pc)
        assertArrayEquals(answer, exchange.read(pc, 0, 100))
    }

    @Test
    fun eachCentralHasItsOwnLongWriteBuffer() {
        val exchange = TapExchange()
        val pc = Any()
        val other = Any()
        val value = challenge(nonce = 5)
        val foreign = challenge(nonce = 6)
        assertEquals(TapWrite.PREPARED, exchange.write(pc, 0, value.copyOfRange(0, 20), true, 0))
        // Another central's parts, its refused part, its execute and its cancel leave this buffer alone.
        assertEquals(TapWrite.PREPARED, exchange.write(other, 0, foreign.copyOfRange(0, 30), true, 0))
        assertEquals(TapWrite.REFUSED, exchange.write(other, 5, foreign.copyOfRange(30, 71), true, 0))
        assertEquals(TapWrite.REFUSED, exchange.execute(other, true, 0))
        assertEquals(TapWrite.PREPARED, exchange.write(other, 0, foreign.copyOfRange(0, 30), true, 0))
        assertEquals(TapWrite.REFUSED, exchange.execute(other, false, 0))
        assertEquals(TapWrite.PREPARED, exchange.write(pc, 20, value.copyOfRange(20, 71), true, 0))
        assertEquals(TapWrite.PREPARED, exchange.write(other, 0, foreign, true, 0))
        assertEquals(TapWrite.ACCEPTED, exchange.execute(pc, true, 10))
        assertArrayEquals(value, exchange.live(10)!!.challenge.bytes())
        assertEquals(pc, exchange.live(10)!!.source)
        // The other central's own buffer is still whole.
        assertEquals(TapWrite.ACCEPTED, exchange.execute(other, true, 20))
        assertArrayEquals(foreign, exchange.live(20)!!.challenge.bytes())
        assertEquals(other, exchange.live(20)!!.source)
    }

    @Test
    fun theStateKeptPerCentralIsBoundedAndTheOldestGoesFirst() {
        assertEquals(4, TapExchange.MAX_CENTRALS)
        val exchange = TapExchange()
        val centrals = List(TapExchange.MAX_CENTRALS + 1) { Any() }
        val value = challenge(nonce = 8)
        for (central in centrals) {
            assertEquals(TapWrite.PREPARED, exchange.write(central, 0, value.copyOfRange(0, 20), true, 0))
        }
        // The fifth long write took the place of the first one; a refused part evicts nobody.
        assertEquals(TapWrite.REFUSED, exchange.write(centrals[0], 20, value.copyOfRange(20, 71), true, 0))
        for (central in centrals.drop(1)) {
            assertEquals(TapWrite.PREPARED, exchange.write(central, 20, value.copyOfRange(20, 71), true, 0))
            assertEquals(TapWrite.ACCEPTED, exchange.execute(central, true, 0))
        }
        // The same bound for the reported MTUs: the oldest report is forgotten (the default again).
        for (central in centrals) exchange.mtu(central, 517)
        val first = answered(exchange, centrals[0])
        exchange.read(centrals[0], 0, 100)
        assertArrayEquals(first.copyOfRange(22, 207), exchange.read(centrals[0], 22, 100))
        val last = answered(exchange, centrals[4], nonce = 2)
        assertArrayEquals(last, exchange.read(centrals[4], 0, 100))
        assertReadsEmptyAtEveryOffset(exchange, centrals[4], 100)
    }

    @Test
    fun clearForgetsTheLongWritesTheLongReadAndTheReportedMtus() {
        val exchange = TapExchange()
        val pc = Any()
        val value = challenge(nonce = 4)
        exchange.mtu(pc, 517)
        exchange.write(pc, 0, value.copyOfRange(0, 20), true, 0)
        exchange.clear()
        assertEquals(TapWrite.REFUSED, exchange.write(pc, 20, value.copyOfRange(20, 71), true, 0))
        assertEquals(TapWrite.REFUSED, exchange.execute(pc, true, 0))
        val answer = answered(exchange, pc)
        exchange.read(pc, 0, 100)
        assertArrayEquals("the default MTU again", answer.copyOfRange(22, 207), exchange.read(pc, 22, 100))
        exchange.clear()
        assertReadsEmptyAtEveryOffset(exchange, pc, 100)
    }

    // ---- Second review round of the follow-ups: cancel, the MTU floor, reset ----------------

    @Test
    fun aCancelledLongWriteOfAWholeChallengeChangesNothing() {
        val exchange = TapExchange()
        val pc = Any()
        val value = challenge(nonce = 9)
        // The whole, well-formed challenge is buffered: only the cancel keeps it from going live.
        assertEquals(TapWrite.PREPARED, exchange.write(pc, 0, value.copyOfRange(0, 40), true, 0))
        assertEquals(TapWrite.PREPARED, exchange.write(pc, 40, value.copyOfRange(40, 71), true, 0))
        assertEquals(TapWrite.REFUSED, exchange.execute(pc, false, 10))
        assertNull("a cancelled write is never live", exchange.live(10))
        assertEquals("the cancel dropped the buffer", TapWrite.REFUSED, exchange.execute(pc, true, 10))
        assertNull(exchange.live(10))
        // The same parts, executed, do go live.
        exchange.write(pc, 0, value.copyOfRange(0, 40), true, 20)
        exchange.write(pc, 40, value.copyOfRange(40, 71), true, 20)
        assertEquals(TapWrite.ACCEPTED, exchange.execute(pc, true, 20))
        assertArrayEquals(value, exchange.live(20)!!.challenge.bytes())
    }

    @Test
    fun anMtuUnderTheAttMinimumCountsAsTheDefault() {
        val pc = Any()
        for (mtu in listOf(22, 5, 1, 0, -1, Int.MIN_VALUE)) {
            // A request 21 bytes after the first is closer than one response of the smallest MTU.
            val exchange = TapExchange()
            exchange.mtu(pc, mtu)
            answered(exchange, pc)
            exchange.read(pc, 0, 100)
            assertNull("mtu $mtu", exchange.read(pc, 21, 100))
            assertReadsEmptyAtEveryOffset(exchange, pc, 100)
            // And the step of the default MTU is served.
            val answer = answered(exchange, pc, nonce = 2)
            exchange.read(pc, 0, 100)
            assertArrayEquals("mtu $mtu", answer.copyOfRange(22, 207), exchange.read(pc, 22, 100))
        }
    }

    @Test
    fun resetForgetsTheChallengeTheAnswersAndTheLongWritesButKeepsTheMtus() {
        val exchange = TapExchange()
        val pc = Any()
        val value = challenge(nonce = 4)
        exchange.mtu(pc, 517)
        // A stored answer, a live challenge and a long write in progress.
        answered(exchange, pc)
        exchange.write(pc, 0, value.copyOfRange(0, 20), true, 0)
        exchange.reset()
        assertNull(exchange.live(1))
        assertReadsEmptyAtEveryOffset(exchange, pc, 1)
        assertEquals(TapWrite.REFUSED, exchange.write(pc, 20, value.copyOfRange(20, 71), true, 1))
        // The link of the PC is still up, so its MTU still counts: one response carries the answer.
        val answer = answered(exchange, pc, nonce = 2)
        assertArrayEquals(answer, exchange.read(pc, 0, 100))
        assertNull("at the default MTU offset 22 would be the next part", exchange.read(pc, 22, 100))
        assertReadsEmptyAtEveryOffset(exchange, pc, 100)
    }

    @Test
    fun anAnswerThatFitsOneResponseHasNoNextPart() {
        val pc = Any()
        // Every offset a long read could go on with at some smaller MTU is refused at once.
        for (mtu in listOf(517, 209)) {
            for (next in listOf(22, 100, 185, 206, 207)) {
                val exchange = TapExchange()
                exchange.mtu(pc, mtu)
                val answer = answered(exchange, pc)
                assertArrayEquals(answer, exchange.read(pc, 0, 100))
                assertNull("mtu $mtu, offset $next", exchange.read(pc, next, 100))
            }
        }
        // The check can fail: without a reported MTU each of these offsets is a next part.
        for (next in listOf(22, 100, 185, 206, 207)) {
            val exchange = TapExchange()
            val answer = answered(exchange, pc)
            exchange.read(pc, 0, 100)
            assertArrayEquals("offset $next", answer.copyOfRange(next, 207), exchange.read(pc, next, 100))
        }
    }

    @Test
    fun aLongReadThatWasEndedRefusesEvenItsNextPart() {
        val pc = Any()
        val enders: List<(TapExchange) -> Unit> = listOf(
            { it.link(pc) },
            { it.reset() },
            { it.clear() },
            { assertArrayEquals(ByteArray(0), it.read(pc, 0, 100)) },
        )
        for (end in enders) {
            val exchange = TapExchange()
            val answer = answered(exchange, pc)
            exchange.read(pc, 0, 100)
            assertArrayEquals(answer.copyOfRange(22, 207), exchange.read(pc, 22, 100))
            end(exchange)
            assertNull("offset 44 would have been the next part", exchange.read(pc, 44, 100))
        }
        // Left alone, the next part is served: the check above can fail.
        val exchange = TapExchange()
        val answer = answered(exchange, pc)
        exchange.read(pc, 0, 100)
        exchange.read(pc, 22, 100)
        assertArrayEquals(answer.copyOfRange(44, 207), exchange.read(pc, 44, 100))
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
