package org.soos.remote

import android.annotation.SuppressLint
import android.app.KeyguardManager
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.bluetooth.BluetoothAdapter
import android.bluetooth.BluetoothDevice
import android.bluetooth.BluetoothGatt
import android.bluetooth.BluetoothGattCharacteristic
import android.bluetooth.BluetoothGattDescriptor
import android.bluetooth.BluetoothGattServer
import android.bluetooth.BluetoothGattServerCallback
import android.bluetooth.BluetoothGattService
import android.bluetooth.BluetoothManager
import android.bluetooth.le.AdvertiseCallback
import android.bluetooth.le.AdvertiseData
import android.bluetooth.le.AdvertiseSettings
import android.bluetooth.le.BluetoothLeAdvertiser
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.PackageManager
import android.content.pm.ServiceInfo
import android.graphics.drawable.Icon
import android.os.Build
import android.os.Handler
import android.os.IBinder
import android.os.Looper
import android.os.ParcelUuid
import android.os.SystemClock
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.security.keystore.StrongBoxUnavailableException
import androidx.annotation.RequiresApi
import androidx.core.content.ContextCompat
import java.security.GeneralSecurityException
import java.security.KeyPairGenerator
import java.security.KeyStore
import java.security.spec.ECGenParameterSpec
import java.util.concurrent.ExecutorService
import java.util.concurrent.Executors

/**
 * The proximity token (GitHub #682, `Docs/PROXIMITY_PAIRING.md` "The phone contract"): a
 * `connectedDevice` foreground service that advertises the soos proximity service (connectable,
 * no device name) and serves the Keystore public key from one read-only characteristic that needs
 * an encrypted, authenticated (bonded) link. Since GitHub #684 the same service also holds the
 * tap unlock's challenge (written by the PC) and response (read by the PC) characteristics, both
 * on that link; [tap] keeps the exchange and [TapNotice] shows "Unlock <PC name>?" while a
 * challenge is live. Started only by the owner from [ProximityActivity],
 * stopped from it or from the "soos active" notification; never restarted by the system. Nothing
 * is logged: no address, no key.
 *
 * Every Bluetooth call needs `BLUETOOTH_CONNECT` or `BLUETOOTH_ADVERTISE`: [start] checks both are
 * granted before any of them, and a revoked permission surfaces as a caught `SecurityException`.
 * The Keystore key is made on [keys] (StrongBox can take seconds); [serve] then opens GATT.
 */
@SuppressLint("MissingPermission")
class ProximityService : Service() {
    private val main = Handler(Looper.getMainLooper())
    private var advertiser: BluetoothLeAdvertiser? = null
    private var receiver = false

    @Volatile private var server: BluetoothGattServer? = null

    @Volatile private var point = ByteArray(0)

    /** One background thread for the Keystore work; shut down in [onDestroy]. */
    private val keys: ExecutorService = Executors.newSingleThreadExecutor()
    private var destroyed = false

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        // A stop the owner asked for (the switch, the notification) is the owner's choice (GitHub #913).
        if (intent?.action == ACTION_START) start() else handle(ProximityEvent.USER_STOP).also { Store(this).token = false }
        return START_NOT_STICKY
    }

    override fun onDestroy() {
        destroyed = true
        keys.shutdownNow()
        handle(ProximityEvent.USER_STOP)
        super.onDestroy()
    }

    /**
     * The typed call, else (below Android 14) the plain one. On 14+ the plain call re-applies the
     * manifest type's prerequisites, so there is no fallback: `false` and the caller stops.
     */
    private fun enterForeground(): Boolean {
        val note = notification()
        try {
            startForeground(NOTIFICATION_ID, note, ServiceInfo.FOREGROUND_SERVICE_TYPE_CONNECTED_DEVICE)
            return true
        } catch (_: RuntimeException) {
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE) return false
        }
        return try { startForeground(NOTIFICATION_ID, note); true } catch (_: RuntimeException) { false }
    }

    private fun start() {
        // Always answer startForegroundService with startForeground, even for a second start.
        if (!enterForeground()) {
            machine.on(ProximityEvent.USER_START)
            handle(ProximityEvent.START_FAILED)
            return
        }
        if (machine.on(ProximityEvent.USER_START) != ProximityAction.START) return changed()
        val granted = ProximityPermissions.required(Build.VERSION.SDK_INT)
            ?.all { checkSelfPermission(it) == PackageManager.PERMISSION_GRANTED } == true
        if (!granted) return handle(ProximityEvent.START_FAILED)
        val manager: BluetoothManager = getSystemService(BluetoothManager::class.java)
            ?: return handle(ProximityEvent.START_FAILED)
        if (manager.adapter?.isEnabled != true) return handle(ProximityEvent.START_FAILED)
        // The key needs user authentication, so a secure screen lock: without one no key work starts.
        val secure = getSystemService(KeyguardManager::class.java)?.isDeviceSecure == true
        if (!secure) return handle(ProximityEvent.NO_SCREEN_LOCK)
        try {
            ContextCompat.registerReceiver(
                this, bluetoothOff, IntentFilter(BluetoothAdapter.ACTION_STATE_CHANGED),
                ContextCompat.RECEIVER_NOT_EXPORTED,
            )
            receiver = true
            keys.execute {
                val key = try {
                    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) ProximityKey.publicPoint() else null
                } catch (_: Throwable) { null } // any failure stops
                main.post { serve(key) }
            }
        } catch (_: RuntimeException) {
            handle(ProximityEvent.START_FAILED)
        }
        changed()
    }

    /** Main thread: opens the GATT server with [key] once the Keystore work is done. */
    private fun serve(key: ByteArray?) {
        // A stop or the end of this instance: nothing to start. A queued result of an earlier start
        // (stop, then start again) finds the server of the first serve and leaves (no second server).
        if (destroyed || machine.state != ProximityState.STARTING) return
        if (server != null) return
        if (key == null) return handle(ProximityEvent.START_FAILED)
        val manager: BluetoothManager = getSystemService(BluetoothManager::class.java)
            ?: return handle(ProximityEvent.START_FAILED)
        try {
            point = key
            val gatt = manager.openGattServer(this, gattCallback) ?: return handle(ProximityEvent.START_FAILED)
            server = gatt
            val service = BluetoothGattService(ProximityContract.SERVICE, BluetoothGattService.SERVICE_TYPE_PRIMARY)
            service.addCharacteristic(
                BluetoothGattCharacteristic(
                    ProximityContract.KEY_CHARACTERISTIC,
                    BluetoothGattCharacteristic.PROPERTY_READ,
                    BluetoothGattCharacteristic.PERMISSION_READ_ENCRYPTED_MITM,
                ),
            )
            service.addCharacteristic(
                BluetoothGattCharacteristic(
                    TapContract.CHALLENGE,
                    BluetoothGattCharacteristic.PROPERTY_WRITE,
                    BluetoothGattCharacteristic.PERMISSION_WRITE_ENCRYPTED_MITM,
                ),
            )
            service.addCharacteristic(
                BluetoothGattCharacteristic(
                    TapContract.RESPONSE,
                    BluetoothGattCharacteristic.PROPERTY_READ,
                    BluetoothGattCharacteristic.PERMISSION_READ_ENCRYPTED_MITM,
                ),
            )
            // Advertising starts in onServiceAdded, once the service can be read.
            if (!gatt.addService(service)) handle(ProximityEvent.START_FAILED)
        } catch (_: RuntimeException) {
            handle(ProximityEvent.START_FAILED)
        }
        changed()
    }

    private fun advertise() {
        if (machine.state != ProximityState.STARTING) return
        val le = getSystemService(BluetoothManager::class.java)?.adapter?.bluetoothLeAdvertiser
            ?: return handle(ProximityEvent.START_FAILED)
        val settings = AdvertiseSettings.Builder()
            .setAdvertiseMode(AdvertiseSettings.ADVERTISE_MODE_BALANCED)
            .setTxPowerLevel(AdvertiseSettings.ADVERTISE_TX_POWER_MEDIUM)
            .setConnectable(true)
            .setTimeout(0)
            .build()
        val data = AdvertiseData.Builder()
            .addServiceUuid(ParcelUuid(ProximityContract.SERVICE))
            .setIncludeDeviceName(false)
            .setIncludeTxPowerLevel(false)
            .build()
        try {
            le.startAdvertising(settings, data, advertiseCallback)
            advertiser = le
        } catch (_: RuntimeException) {
            handle(ProximityEvent.START_FAILED)
        }
    }

    /** Runs [event] through the machine; any stop tears everything down. Main thread only. */
    private fun handle(event: ProximityEvent) {
        machine.on(event)
        if (machine.state == ProximityState.STOPPED) tearDown()
        changed()
    }

    private fun tearDown() {
        try {
            advertiser?.stopAdvertising(advertiseCallback)
        } catch (_: RuntimeException) {
            // Bluetooth is already off or the permission was revoked: nothing is advertised.
        }
        advertiser = null
        try {
            server?.close()
        } catch (_: RuntimeException) {
            // Same: the server died with the adapter.
        }
        server = null
        if (receiver) {
            unregisterReceiver(bluetoothOff)
            receiver = false
        }
        point = ByteArray(0)
        tap.clear()
        main.removeCallbacks(tapExpiry)
        TapNotice.cancel(this)
        stopForeground(STOP_FOREGROUND_REMOVE)
        stopSelf()
    }

    private fun changed() {
        listener?.invoke()
    }

    /** Main thread: one steady tap notification while challenges keep coming (GitHub #913). */
    private fun tapChanged() {
        main.removeCallbacks(tapExpiry)
        val now = SystemClock.elapsedRealtime()
        val live = tap.live(now)
        val rule = TapNotice.rule
        val step = if (machine.state == ProximityState.STOPPED) rule.clear()
            else rule.at(live?.source, live?.expiresAt ?: now, now)
        if (step == TapNoticeStep.POST) TapNotice.show(this, TapLabel.title(Store(this).origin))
        if (step == TapNoticeStep.CANCEL) TapNotice.cancel(this)
        if (step == TapNoticeStep.POST || step == TapNoticeStep.KEEP) main.postDelayed(tapExpiry, rule.delay(now))
    }

    private val tapExpiry = Runnable { tapChanged() }

    private fun notification(): Notification {
        getSystemService(NotificationManager::class.java).createNotificationChannel(
            NotificationChannel(CHANNEL, "Proximity token", NotificationManager.IMPORTANCE_LOW),
        )
        val open = PendingIntent.getActivity(
            this, 0, Intent(this, ProximityActivity::class.java), PendingIntent.FLAG_IMMUTABLE,
        )
        val stop = PendingIntent.getService(
            this, 0, Intent(this, ProximityService::class.java).setAction(ACTION_STOP), PendingIntent.FLAG_IMMUTABLE,
        )
        val icon = Icon.createWithResource(this, R.drawable.ic_launcher_monochrome)
        return Notification.Builder(this, CHANNEL)
            .setSmallIcon(R.drawable.ic_launcher_monochrome)
            .setContentTitle(NOTIFICATION_TITLE)
            .setContentText("This phone is the proximity token of your PC.")
            .setOngoing(true)
            .setContentIntent(open)
            .addAction(Notification.Action.Builder(icon, "Stop", stop).build())
            .build()
    }

    private val advertiseCallback = object : AdvertiseCallback() {
        override fun onStartSuccess(settingsInEffect: AdvertiseSettings) {
            main.post { handle(ProximityEvent.ADVERTISING_STARTED) }
        }

        override fun onStartFailure(errorCode: Int) {
            main.post { handle(ProximityEvent.START_FAILED) }
        }
    }

    private val bluetoothOff = object : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent) {
            val state = intent.getIntExtra(BluetoothAdapter.EXTRA_STATE, BluetoothAdapter.ERROR)
            if (state == BluetoothAdapter.STATE_TURNING_OFF || state == BluetoothAdapter.STATE_OFF) {
                handle(ProximityEvent.BLUETOOTH_OFF)
            }
        }
    }

    /**
     * GATT requests arrive on a binder thread. Reads: the public key and the tap response; writes:
     * the tap challenge only, with a response. Everything else is refused. The exchange follows
     * each link (up, down, its ATT MTU) to end a long read or write with it.
     */
    private val gattCallback = object : BluetoothGattServerCallback() {
        override fun onServiceAdded(status: Int, service: BluetoothGattService) {
            main.post {
                if (status == BluetoothGatt.GATT_SUCCESS) advertise() else handle(ProximityEvent.START_FAILED)
            }
        }

        override fun onConnectionStateChange(device: BluetoothDevice, status: Int, newState: Int) = tap.link(device)

        override fun onMtuChanged(device: BluetoothDevice, mtu: Int) = tap.mtu(device, mtu)

        override fun onCharacteristicReadRequest(
            device: BluetoothDevice,
            requestId: Int,
            offset: Int,
            characteristic: BluetoothGattCharacteristic,
        ) {
            val value = when (characteristic.uuid) {
                ProximityContract.KEY_CHARACTERISTIC -> ProximityContract.readSlice(point, offset)
                TapContract.RESPONSE -> tap.read(device, offset, SystemClock.elapsedRealtime())
                else -> return respond(device, requestId, BluetoothGatt.GATT_READ_NOT_PERMITTED, null)
            }
            if (value == null) {
                respond(device, requestId, BluetoothGatt.GATT_INVALID_OFFSET, null)
            } else {
                respond(device, requestId, BluetoothGatt.GATT_SUCCESS, value, offset)
            }
        }

        override fun onDescriptorReadRequest(
            device: BluetoothDevice,
            requestId: Int,
            offset: Int,
            descriptor: BluetoothGattDescriptor,
        ) = respond(device, requestId, BluetoothGatt.GATT_READ_NOT_PERMITTED, null)

        override fun onCharacteristicWriteRequest(
            device: BluetoothDevice,
            requestId: Int,
            characteristic: BluetoothGattCharacteristic,
            preparedWrite: Boolean,
            responseNeeded: Boolean,
            offset: Int,
            value: ByteArray,
        ) {
            // Only a write with response to the challenge characteristic is ever taken.
            if (!responseNeeded) return
            if (characteristic.uuid != TapContract.CHALLENGE) {
                return respond(device, requestId, BluetoothGatt.GATT_REQUEST_NOT_SUPPORTED, null)
            }
            when (tap.write(device, offset, value, preparedWrite, SystemClock.elapsedRealtime())) {
                TapWrite.ACCEPTED -> {
                    main.post { tapChanged() }
                    respond(device, requestId, BluetoothGatt.GATT_SUCCESS, null)
                }
                TapWrite.PREPARED -> respond(device, requestId, BluetoothGatt.GATT_SUCCESS, value, offset)
                TapWrite.REFUSED -> respond(device, requestId, BluetoothGatt.GATT_FAILURE, null)
            }
        }

        override fun onDescriptorWriteRequest(
            device: BluetoothDevice,
            requestId: Int,
            descriptor: BluetoothGattDescriptor,
            preparedWrite: Boolean,
            responseNeeded: Boolean,
            offset: Int,
            value: ByteArray,
        ) {
            if (responseNeeded) respond(device, requestId, BluetoothGatt.GATT_REQUEST_NOT_SUPPORTED, null)
        }

        override fun onExecuteWrite(device: BluetoothDevice, requestId: Int, execute: Boolean) {
            val result = tap.execute(device, execute, SystemClock.elapsedRealtime())
            if (result == TapWrite.ACCEPTED) main.post { tapChanged() }
            val ok = result == TapWrite.ACCEPTED || !execute
            respond(device, requestId, if (ok) BluetoothGatt.GATT_SUCCESS else BluetoothGatt.GATT_FAILURE, null)
        }

        private fun respond(device: BluetoothDevice, requestId: Int, status: Int, value: ByteArray?, offset: Int = 0) {
            try {
                server?.sendResponse(device, requestId, status, offset, value)
            } catch (_: RuntimeException) {
                // The link or the permission is gone; the PC times out and retries.
            }
        }
    }

    companion object {
        const val ACTION_START = "org.soos.remote.proximity.START"
        const val ACTION_STOP = "org.soos.remote.proximity.STOP"
        const val NOTIFICATION_TITLE = "soos active"
        private const val CHANNEL = "proximity"
        private const val NOTIFICATION_ID = 2

        /** One machine per process: a new process starts stopped, as the service does. */
        private val machine = ProximityMachine()

        /** The tap exchange of the GATT server; read by [ProximityTapActivity]. */
        val tap = TapExchange()

        val state: ProximityState get() = machine.state
        val stoppedBy: ProximityEvent? get() = machine.stoppedBy

        /** Called on the main thread after every event; set by the visible [ProximityActivity]. */
        var listener: (() -> Unit)? = null
    }
}

/**
 * The Keystore key of the proximity token: P-256, purpose `SIGN` (the challenge of #684), in
 * StrongBox when the phone has one, created once and reused. Since #684 it is the key of alias
 * [TapContract.SIGNING_KEY_ALIAS], which needs the owner's strong biometric or device credential
 * for every signature (so the phone needs a screen lock); the earlier key without that rule
 * ([ProximityContract.KEY_ALIAS]) is deleted, and a phone paired with it must be paired again.
 * The private key never leaves the Keystore; only the public key's X.509 encoding is read, as
 * its uncompressed point.
 */
@RequiresApi(Build.VERSION_CODES.S)
private object ProximityKey {
    private const val KEYSTORE = "AndroidKeyStore"

    fun publicPoint(): ByteArray {
        val store = KeyStore.getInstance(KEYSTORE).apply { load(null) }
        if (store.containsAlias(ProximityContract.KEY_ALIAS)) store.deleteEntry(ProximityContract.KEY_ALIAS)
        if (store.getCertificate(TapContract.SIGNING_KEY_ALIAS) == null) {
            try {
                generate(strongBox = true)
            } catch (_: StrongBoxUnavailableException) {
                generate(strongBox = false)
            }
        }
        val certificate = store.getCertificate(TapContract.SIGNING_KEY_ALIAS)
            ?: throw GeneralSecurityException("no proximity key")
        return Sec1.uncompressedPoint(certificate.publicKey.encoded)
    }

    private fun generate(strongBox: Boolean) {
        val spec = KeyGenParameterSpec.Builder(TapContract.SIGNING_KEY_ALIAS, KeyProperties.PURPOSE_SIGN)
            .setAlgorithmParameterSpec(ECGenParameterSpec("secp256r1"))
            .setDigests(KeyProperties.DIGEST_SHA256)
            .setUserAuthenticationRequired(true)
            .setUserAuthenticationParameters(0, KeyProperties.AUTH_BIOMETRIC_STRONG or KeyProperties.AUTH_DEVICE_CREDENTIAL)
            .setInvalidatedByBiometricEnrollment(false)
            .setIsStrongBoxBacked(strongBox)
            .build()
        val generator = KeyPairGenerator.getInstance(KeyProperties.KEY_ALGORITHM_EC, KEYSTORE)
        generator.initialize(spec)
        generator.generateKeyPair()
    }
}
