package org.soos.remote

import java.math.BigInteger
import java.security.KeyFactory
import java.security.KeyPairGenerator
import java.security.interfaces.ECPublicKey
import java.security.spec.ECGenParameterSpec
import java.security.spec.X509EncodedKeySpec
import java.util.UUID
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Test

/**
 * The pure parts of the proximity token (GitHub #682, spec
 * AI/architect_spec_android_proximity_service.md §3, matrix PXA1 and PXA4). No Android framework.
 *
 * - `ProximityContract`: the UUIDs of `crates/proximity/src/gatt.rs` and the GATT long-read slice.
 * - `Sec1.uncompressedPoint(spki)`: the 65-byte `0x04 ‖ X ‖ Y` point of an X.509 P-256 key.
 * - `ProximityPermissions`: Android 12+ only; the Bluetooth pair is required, notifications optional.
 * - `ProximityMachine`: the start/stop state machine of the service.
 */
class ProximityTest {
    @Test
    fun uuidsMatchTheRustContract() {
        // Byte-equal to soos_proximity::PROXIMITY_SERVICE_UUID and PROXIMITY_KEY_CHARACTERISTIC_UUID.
        assertEquals("d9c06436-ec18-47d9-af3f-f640b35b969d", ProximityContract.SERVICE_UUID)
        assertEquals("7f194246-4ca5-4327-88c6-81a2ed39e496", ProximityContract.KEY_CHARACTERISTIC_UUID)
        assertEquals(UUID.fromString(ProximityContract.SERVICE_UUID), ProximityContract.SERVICE)
        assertEquals(UUID.fromString(ProximityContract.KEY_CHARACTERISTIC_UUID), ProximityContract.KEY_CHARACTERISTIC)
        // Canonical lowercase form, as the PC compares it.
        assertEquals(ProximityContract.SERVICE_UUID, ProximityContract.SERVICE.toString())
        assertEquals(ProximityContract.KEY_CHARACTERISTIC_UUID, ProximityContract.KEY_CHARACTERISTIC.toString())
        assertEquals("soos-proximity-v1", ProximityContract.KEY_ALIAS)
    }

    @Test
    fun knownX509KeyGivesItsUncompressedPoint() {
        val point = Sec1.uncompressedPoint(hex(KNOWN_SPKI))
        assertEquals(Sec1.POINT_LENGTH, point.size)
        assertEquals(65, point.size)
        assertEquals(0x04.toByte(), point[0])
        assertArrayEquals(hex(KNOWN_POINT), point)
    }

    @Test
    fun generatedKeyRoundTrips() {
        repeat(8) {
            val generator = KeyPairGenerator.getInstance("EC")
            generator.initialize(ECGenParameterSpec("secp256r1"))
            val key = generator.generateKeyPair().public as ECPublicKey
            val point = Sec1.uncompressedPoint(key.encoded)
            assertEquals(65, point.size)
            assertEquals(0x04.toByte(), point[0])
            assertArrayEquals(fixed(key.w.affineX), point.copyOfRange(1, 33))
            assertArrayEquals(fixed(key.w.affineY), point.copyOfRange(33, 65))
            // The point re-wrapped in the fixed prefix is the same public key.
            val rebuilt = KeyFactory.getInstance("EC")
                .generatePublic(X509EncodedKeySpec(hex(PREFIX) + point)) as ECPublicKey
            assertEquals(key.w, rebuilt.w)
        }
    }

    @Test
    fun anythingButAnUncompressedP256KeyIsRefused() {
        val good = hex(KNOWN_SPKI)
        val compressed = good.copyOf().also { it[26] = 0x02 }
        val otherCurve = good.copyOf().also { it[22] = 0x08 } // another curve OID, same length
        val badHeader = good.copyOf().also { it[0] = 0x31 }
        for (bad in listOf(
            ByteArray(0),
            good.copyOf(good.size - 1),
            good + byteArrayOf(0),
            good.copyOfRange(26, good.size), // a bare point is not an X.509 key
            compressed,
            otherCurve,
            badHeader,
        )) {
            assertThrows(IllegalArgumentException::class.java) { Sec1.uncompressedPoint(bad) }
        }
    }

    @Test
    fun longReadSlices() {
        val value = hex(KNOWN_POINT)
        assertArrayEquals(value, ProximityContract.readSlice(value, 0))
        assertArrayEquals(value.copyOfRange(22, 65), ProximityContract.readSlice(value, 22))
        assertArrayEquals(ByteArray(0), ProximityContract.readSlice(value, 65))
        assertNull(ProximityContract.readSlice(value, 66))
        assertNull(ProximityContract.readSlice(value, -1))
    }

    @Test
    fun permissionsNeedAndroid12() {
        assertNull(ProximityPermissions.required(29))
        assertNull(ProximityPermissions.required(30))
        val bluetooth = listOf(
            "android.permission.BLUETOOTH_ADVERTISE",
            "android.permission.BLUETOOTH_CONNECT",
        )
        for (sdk in 31..36) assertEquals(bluetooth, ProximityPermissions.required(sdk))
        assertEquals(emptyList<String>(), ProximityPermissions.optional(31))
        assertEquals(emptyList<String>(), ProximityPermissions.optional(32))
        for (sdk in 33..36) {
            assertEquals(listOf("android.permission.POST_NOTIFICATIONS"), ProximityPermissions.optional(sdk))
        }
    }

    @Test
    fun startThenAdvertisingRuns() {
        val machine = ProximityMachine()
        assertEquals(ProximityState.STOPPED, machine.state)
        assertNull(machine.stoppedBy)
        assertEquals(ProximityAction.START, machine.on(ProximityEvent.USER_START))
        assertEquals(ProximityState.STARTING, machine.state)
        assertEquals(ProximityAction.NONE, machine.on(ProximityEvent.ADVERTISING_STARTED))
        assertEquals(ProximityState.RUNNING, machine.state)
        // A second start never starts twice.
        assertEquals(ProximityAction.NONE, machine.on(ProximityEvent.USER_START))
        assertEquals(ProximityState.RUNNING, machine.state)
        assertEquals(ProximityAction.STOP, machine.on(ProximityEvent.USER_STOP))
        assertEquals(ProximityState.STOPPED, machine.state)
        assertEquals(ProximityEvent.USER_STOP, machine.stoppedBy)
    }

    @Test
    fun everyStopEventStopsFromStartingOrRunning() {
        for (stop in listOf(ProximityEvent.USER_STOP, ProximityEvent.START_FAILED, ProximityEvent.BLUETOOTH_OFF)) {
            val starting = ProximityMachine()
            starting.on(ProximityEvent.USER_START)
            assertEquals(ProximityAction.STOP, starting.on(stop))
            assertEquals(ProximityState.STOPPED, starting.state)
            assertEquals(stop, starting.stoppedBy)

            val running = ProximityMachine()
            running.on(ProximityEvent.USER_START)
            running.on(ProximityEvent.ADVERTISING_STARTED)
            assertEquals(ProximityAction.STOP, running.on(stop))
            assertEquals(ProximityState.STOPPED, running.state)
            assertEquals(stop, running.stoppedBy)
        }
    }

    @Test
    fun nothingButTheUserStartsIt() {
        for (event in listOf(
            ProximityEvent.USER_STOP,
            ProximityEvent.ADVERTISING_STARTED,
            ProximityEvent.START_FAILED,
            ProximityEvent.BLUETOOTH_OFF,
        )) {
            val machine = ProximityMachine()
            assertEquals(ProximityAction.NONE, machine.on(event))
            assertEquals(ProximityState.STOPPED, machine.state)
        }
        // A late advertising callback after a stop never resurrects the service.
        val machine = ProximityMachine()
        machine.on(ProximityEvent.USER_START)
        machine.on(ProximityEvent.START_FAILED)
        assertEquals(ProximityAction.NONE, machine.on(ProximityEvent.ADVERTISING_STARTED))
        assertEquals(ProximityState.STOPPED, machine.state)
        assertEquals(ProximityEvent.START_FAILED, machine.stoppedBy)
        // A new user start clears the last stop reason.
        assertEquals(ProximityAction.START, machine.on(ProximityEvent.USER_START))
        assertNull(machine.stoppedBy)
    }

    /** Review follow-up of #896 (GitHub #684): the key needs a screen lock, and the screen says so. */
    @Test
    fun aMissingScreenLockStopsTheStartAndIsTheReasonKept() {
        val machine = ProximityMachine()
        assertEquals(ProximityAction.NONE, machine.on(ProximityEvent.NO_SCREEN_LOCK))
        assertEquals(ProximityState.STOPPED, machine.state)
        assertNull("nothing was starting", machine.stoppedBy)
        machine.on(ProximityEvent.USER_START)
        assertEquals(ProximityAction.STOP, machine.on(ProximityEvent.NO_SCREEN_LOCK))
        assertEquals(ProximityState.STOPPED, machine.state)
        assertEquals(ProximityEvent.NO_SCREEN_LOCK, machine.stoppedBy)
        // A stop like the others: later callbacks change nothing, the next start clears the reason.
        assertEquals(ProximityAction.NONE, machine.on(ProximityEvent.ADVERTISING_STARTED))
        assertEquals(ProximityAction.NONE, machine.on(ProximityEvent.START_FAILED))
        assertEquals(ProximityEvent.NO_SCREEN_LOCK, machine.stoppedBy)
        assertEquals(ProximityAction.START, machine.on(ProximityEvent.USER_START))
        assertNull(machine.stoppedBy)
        machine.on(ProximityEvent.ADVERTISING_STARTED)
        assertEquals(ProximityAction.STOP, machine.on(ProximityEvent.NO_SCREEN_LOCK))
        assertEquals(ProximityEvent.NO_SCREEN_LOCK, machine.stoppedBy)
    }

    private companion object {
        const val PREFIX = "3059301306072a8648ce3d020106082a8648ce3d030107034200"
        const val KNOWN_POINT = "04d6ba3d557b8f822f2a955284960c701237b05a08dede44687797e890cbe6a768" +
            "8c15a6a51527d55ea62857b693dbe84d6edbfaade0929de6fbf50afdac450b34"
        const val KNOWN_SPKI = PREFIX + KNOWN_POINT

        fun hex(text: String) = ByteArray(text.length / 2) { text.substring(2 * it, 2 * it + 2).toInt(16).toByte() }

        /** [value] as 32 big-endian bytes (a coordinate below 2^248 has leading zeros). */
        fun fixed(value: BigInteger): ByteArray {
            val bytes = value.toByteArray().dropWhile { it == 0.toByte() }.toByteArray()
            return ByteArray(32 - bytes.size) + bytes
        }
    }
}
