package org.soos.remote

import java.util.UUID

/**
 * The phone contract of the proximity token (GitHub #682, `Docs/PROXIMITY_PAIRING.md` "The phone
 * contract"). Pure: no Android framework call, pinned by `ProximityTest` and, for the UUIDs, by
 * `soos-invariants::android_proximity_contract` against `crates/proximity/src/gatt.rs`.
 */
object ProximityContract {
    /** `soos_proximity::PROXIMITY_SERVICE_UUID`, advertised and served over GATT. */
    const val SERVICE_UUID = "d9c06436-ec18-47d9-af3f-f640b35b969d"

    /** `soos_proximity::PROXIMITY_KEY_CHARACTERISTIC_UUID`, the read-only public key. */
    const val KEY_CHARACTERISTIC_UUID = "7f194246-4ca5-4327-88c6-81a2ed39e496"

    /** Alias of the Keystore key whose public half the characteristic serves. */
    const val KEY_ALIAS = "soos-proximity-v1"

    val SERVICE: UUID = UUID.fromString(SERVICE_UUID)
    val KEY_CHARACTERISTIC: UUID = UUID.fromString(KEY_CHARACTERISTIC_UUID)

    /** The answer to a (long) read at [offset], or `null` for an offset outside the value. */
    fun readSlice(value: ByteArray, offset: Int): ByteArray? =
        if (offset in 0..value.size) value.copyOfRange(offset, value.size) else null
}

/** The uncompressed SEC1 form of a P-256 public key (65 bytes, `0x04 ‖ X ‖ Y`). */
object Sec1 {
    const val POINT_LENGTH = 65

    /** The fixed DER prefix of an X.509 SubjectPublicKeyInfo of a named-curve P-256 key. */
    private val PREFIX = "3059301306072a8648ce3d020106082a8648ce3d030107034200"
        .chunked(2).map { it.toInt(16).toByte() }.toByteArray()

    /**
     * The point of [spki], the X.509 encoding of a P-256 public key. Anything else (another
     * curve, a compressed point, a different length or header) is refused: no lenient parsing.
     */
    fun uncompressedPoint(spki: ByteArray): ByteArray {
        require(spki.size == PREFIX.size + POINT_LENGTH) { "not a P-256 public key" }
        require(PREFIX.indices.all { spki[it] == PREFIX[it] }) { "not a P-256 public key" }
        require(spki[PREFIX.size] == 0x04.toByte()) { "not an uncompressed point" }
        return spki.copyOfRange(PREFIX.size, spki.size)
    }
}

/**
 * The run-time permissions of the proximity token. Android 12 (API 31) or later only: older
 * releases need the legacy `BLUETOOTH` / `BLUETOOTH_ADMIN` permissions, which the app does not
 * hold. Notifications are optional: the foreground service runs without them.
 */
object ProximityPermissions {
    const val MIN_SDK = 31
    private const val NOTIFICATIONS_SDK = 33

    fun required(sdk: Int): List<String>? = if (sdk < MIN_SDK) null else listOf(
        "android.permission.BLUETOOTH_ADVERTISE",
        "android.permission.BLUETOOTH_CONNECT",
    )

    fun optional(sdk: Int): List<String> =
        if (sdk >= NOTIFICATIONS_SDK) listOf("android.permission.POST_NOTIFICATIONS") else emptyList()
}

/** Whether a broadcast resumes the token (GitHub #913): the owner left it on and nothing it needs is missing. */
object TokenResume {
    val ACTIONS = setOf("android.intent.action.BOOT_COMPLETED", "android.intent.action.MY_PACKAGE_REPLACED")
    fun wanted(action: String?, choice: Boolean?, granted: Boolean, bluetooth: Boolean, screenLock: Boolean) =
        action in ACTIONS && choice == true && granted && bluetooth && screenLock
}

enum class ProximityState { STOPPED, STARTING, RUNNING }

/** [NO_SCREEN_LOCK]: the phone has no secure screen lock, which the signing key of #684 needs. */
enum class ProximityEvent { USER_START, USER_STOP, ADVERTISING_STARTED, START_FAILED, BLUETOOTH_OFF, NO_SCREEN_LOCK }

/** What the service does after an event. */
enum class ProximityAction { NONE, START, STOP }

/**
 * The start/stop rule of the service: only the owner's choice starts it (#913); any stop event stops it from
 * starting or running; anything else changes nothing (a second start, a late advertising
 * callback after a stop). [stoppedBy] is the event of the last stop, for the screen.
 */
class ProximityMachine {
    var state = ProximityState.STOPPED
        private set
    var stoppedBy: ProximityEvent? = null
        private set

    @Synchronized
    fun on(event: ProximityEvent): ProximityAction = when (event) {
        ProximityEvent.USER_START -> if (state == ProximityState.STOPPED) {
            state = ProximityState.STARTING
            stoppedBy = null
            ProximityAction.START
        } else {
            ProximityAction.NONE
        }
        ProximityEvent.ADVERTISING_STARTED -> {
            if (state == ProximityState.STARTING) state = ProximityState.RUNNING
            ProximityAction.NONE
        }
        ProximityEvent.USER_STOP, ProximityEvent.START_FAILED, ProximityEvent.BLUETOOTH_OFF,
        ProximityEvent.NO_SCREEN_LOCK ->
            if (state == ProximityState.STOPPED) {
                ProximityAction.NONE
            } else {
                state = ProximityState.STOPPED
                stoppedBy = event
                ProximityAction.STOP
            }
    }
}
