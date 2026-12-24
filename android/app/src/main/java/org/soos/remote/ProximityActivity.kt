package org.soos.remote

import android.annotation.SuppressLint
import android.app.Activity
import android.app.KeyguardManager
import android.bluetooth.BluetoothManager
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Build
import android.os.Bundle
import android.widget.Button
import android.widget.LinearLayout
import android.widget.TextView

/** The one start of the token, for the switch and [ProximityResume]; `false` when Android refuses it. */
internal fun startToken(context: Context): Boolean = try {
    context.startForegroundService(Intent(context, ProximityService::class.java).setAction(ProximityService.ACTION_START))
    true
} catch (_: RuntimeException) { false }

/** Resumes the token after an update or a reboot when the owner left it on (GitHub #913); one try. */
class ProximityResume : BroadcastReceiver() {
    @SuppressLint("MissingPermission") // The adapter state needs no permission on Android 12+.
    override fun onReceive(context: Context, intent: Intent) {
        val granted = ProximityPermissions.required(Build.VERSION.SDK_INT)
            ?.all { context.checkSelfPermission(it) == PackageManager.PERMISSION_GRANTED } == true
        val bluetooth = context.getSystemService(BluetoothManager::class.java)?.adapter?.isEnabled == true
        val secure = context.getSystemService(KeyguardManager::class.java)?.isDeviceSecure == true
        if (TokenResume.wanted(intent.action, Store(context).token, granted, bluetooth, secure)) startToken(context)
    }
}

/**
 * The owner's switch of the proximity token (GitHub #682): one button turns [ProximityService] on
 * (after the run-time permission request) or off. Not exported; opened from the launcher's
 * "Proximity token" shortcut and from the "soos active" notification. It never shows the key.
 */
class ProximityActivity : Activity() {
    private lateinit var status: TextView
    private lateinit var toggle: Button
    private var note: String? = null

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val layout = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            val pad = (24 * resources.displayMetrics.density).toInt()
            setPadding(pad, pad, pad, pad)
        }
        layout.addView(TextView(this).apply { textSize = 18f; text = INTRO_TEXT })
        status = TextView(this).apply { textSize = 16f }
        toggle = Button(this).apply {
            filterTouchesWhenObscured = true
            setOnClickListener { onToggle() }
        }
        layout.addView(status)
        layout.addView(toggle)
        setContentView(layout)
    }

    override fun onResume() {
        super.onResume()
        ProximityService.listener = ::render
        render()
    }

    override fun onPause() {
        ProximityService.listener = null
        super.onPause()
    }

    private fun onToggle() {
        note = null
        if (ProximityService.state != ProximityState.STOPPED) {
            startService(Intent(this, ProximityService::class.java).setAction(ProximityService.ACTION_STOP))
            return render()
        }
        val required = ProximityPermissions.required(Build.VERSION.SDK_INT)
            ?: return render()
        val missing = (required + ProximityPermissions.optional(Build.VERSION.SDK_INT))
            .filter { checkSelfPermission(it) != PackageManager.PERMISSION_GRANTED }
        if (missing.isEmpty()) start() else requestPermissions(missing.toTypedArray(), REQUEST)
    }

    override fun onRequestPermissionsResult(requestCode: Int, permissions: Array<out String>, grantResults: IntArray) {
        super.onRequestPermissionsResult(requestCode, permissions, grantResults)
        if (requestCode != REQUEST) return
        val required = ProximityPermissions.required(Build.VERSION.SDK_INT) ?: return render()
        if (required.all { checkSelfPermission(it) == PackageManager.PERMISSION_GRANTED }) {
            start()
        } else {
            note = DENIED_TEXT
            render()
        }
    }

    // Reached only on Android 12 or later (ProximityPermissions.required), where reading the
    // adapter state needs no permission.
    @SuppressLint("MissingPermission")
    private fun start() {
        if (getSystemService(BluetoothManager::class.java)?.adapter?.isEnabled != true) {
            note = BLUETOOTH_TEXT
            return render()
        }
        if (startToken(this)) Store(this).token = true else note = FAILED_TEXT
        render()
    }

    private fun render() {
        val supported = ProximityPermissions.required(Build.VERSION.SDK_INT) != null
        val state = ProximityService.state
        status.text = note ?: when {
            !supported -> UNSUPPORTED_TEXT
            state == ProximityState.RUNNING -> "On: ${ProximityService.NOTIFICATION_TITLE}."
            state == ProximityState.STARTING -> "Starting..."
            ProximityService.stoppedBy == ProximityEvent.BLUETOOTH_OFF -> "Off: Bluetooth was turned off."
            ProximityService.stoppedBy == ProximityEvent.NO_SCREEN_LOCK -> SCREEN_LOCK_TEXT
            ProximityService.stoppedBy == ProximityEvent.START_FAILED -> FAILED_TEXT
            else -> "Off."
        }
        toggle.isEnabled = supported
        toggle.text = if (state == ProximityState.STOPPED) START_TEXT else STOP_TEXT
    }

    private companion object {
        const val REQUEST = 1
        const val INTRO_TEXT = "Use this phone as a proximity token: your PC accepts face " +
            "unlock only while this phone is near. Pair it once with sudo soos-admin proximity pair."
        const val START_TEXT = "Use this phone as a proximity token"
        const val STOP_TEXT = "Stop using this phone"
        const val UNSUPPORTED_TEXT = "The proximity token needs Android 12 or later."
        const val DENIED_TEXT = "Off: the Nearby devices permission is needed."
        const val BLUETOOTH_TEXT = "Off: turn Bluetooth on first."
        const val SCREEN_LOCK_TEXT = "Off: set a screen lock on this phone first (PIN, pattern or " +
            "password). The key of the proximity token needs one."
        const val FAILED_TEXT = "Off: the proximity token could not start. Check that Bluetooth is on."
    }
}
