package org.soos.remote

import android.Manifest
import android.app.Activity
import android.content.Intent
import android.os.Build
import android.os.Bundle
import android.os.SystemClock
import android.widget.Button
import android.widget.CheckBox
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView

/**
 * The pairing screen (GitHub #735, #899): the `soos://pair?origin=<origin>` handler and, opened
 * without a link, the unpaired screen (scan the QR code or type the PC address). Every path
 * shows the host and stores the origin only when the user taps Pair.
 */
class LinkActivity : Activity() {
    private lateinit var layout: LinearLayout
    private var target: PairingTarget? = null
    private var scanning = false

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val link = if (intent.action == Intent.ACTION_VIEW) intent.dataString else null
        layout = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            val pad = (24 * resources.displayMetrics.density).toInt()
            setPadding(pad, pad, pad, pad)
        }
        setContentView(ScrollView(this).apply { addView(layout) })
        val kept = lastNonConfigurationInstance as? PairingTarget
            ?: link?.let(OriginPolicy::fromLink)?.let { PairingTarget(it, null) }
        if (kept != null) confirm(kept) else unpaired(if (link == null) null else INVALID_TEXT)
    }

    /** The target waiting for the Pair tap survives a rotation in memory only. */
    override fun onRetainNonConfigurationInstance(): Any? = target

    private fun unpaired(note: String?) {
        target = null
        // One scan screen at a time, so a double tap gives one result.
        val scan = {
            if (!scanning) startActivityForResult(Intent(this, ScanActivity::class.java), SCAN)
            scanning = true
        }
        PairingScreen.show(this, layout, note, scan, ::confirm)
    }

    override fun onActivityResult(requestCode: Int, resultCode: Int, data: Intent?) {
        super.onActivityResult(requestCode, resultCode, data)
        if (requestCode != SCAN) return
        scanning = false
        // The scanned text comes through process memory and is parsed again here: only
        // OriginPolicy decides what may be paired.
        val scanned = ScanHandOff.take()?.let(PairingInput::fromQr)
        when {
            resultCode == RESULT_OK && scanned != null -> confirm(scanned)
            // A result without its text (the app was restarted in between): scan again.
            resultCode == RESULT_OK -> unpaired(null)
            resultCode == ScanActivity.RESULT_DENIED -> unpaired(PairingText.CAMERA_DENIED)
            resultCode == ScanActivity.RESULT_FAILED -> unpaired(PairingText.CAMERA_FAILED)
        }
    }

    private fun confirm(next: PairingTarget) {
        target = next
        layout.removeAllViews()
        layout.addView(TextView(this).apply { textSize = 18f; text = OriginPolicy.pairQuestion(next.origin) })
        val store = Store(this)
        val alert = CheckBox(this).apply {
            setText(ALERT_TEXT)
            isChecked = store.heartbeat
            setOnCheckedChangeListener { _, checked ->
                if (checked && Build.VERSION.SDK_INT >= 33) {
                    requestPermissions(arrayOf(Manifest.permission.POST_NOTIFICATIONS), 0)
                }
            }
        }
        val pair = Button(this).apply {
            setText(PAIR_TEXT)
            filterTouchesWhenObscured = true
            setOnClickListener {
                store.origin = next.origin
                store.heartbeat = alert.isChecked
                store.tracker = ReachabilityTracker()
                if (alert.isChecked) Heartbeat.schedule(this@LinkActivity) else Heartbeat.cancel(this@LinkActivity)
                // A scanned enrollment code reaches the page once, from memory (never stored).
                PendingEnroll.put(next.code, SystemClock.elapsedRealtime())
                // A fresh task, so a live session of a previously paired PC never survives a re-pair.
                startActivity(
                    Intent(this@LinkActivity, Launcher::class.java)
                        .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TASK),
                )
                finish()
            }
        }
        layout.addView(alert)
        layout.addView(pair)
    }

    private companion object {
        const val SCAN = 1
        const val INVALID_TEXT = "This pairing link is not valid. Nothing was changed."
        const val ALERT_TEXT = "Alert me when the PC is unreachable"
        const val PAIR_TEXT = "Pair"
    }
}

/**
 * The origin rules of the pairing link (pure, pinned by `OriginPolicyTest`): `https` only, a
 * lower-case ASCII host under `.ts.net`, nothing after it but an optional `/`. No URI class
 * decides: their lenient parsing differs across API levels.
 */
object OriginPolicy {
    private const val SCHEME = "https://"
    private const val SUFFIX = ".ts.net"
    private const val LINK = "soos://pair?origin="
    private const val MAX_HOST = 253
    private const val MAX_INPUT = MAX_HOST + 8
    private const val MAX_LINK = 3 * MAX_INPUT

    /** The normalized origin `https://<host>` of [raw], or `null`. */
    fun parse(raw: String): String? {
        if (raw.length > MAX_INPUT || raw.any { it < '!' || it > '~' }) return null
        if (!raw.startsWith(SCHEME, ignoreCase = true)) return null
        val host = raw.substring(SCHEME.length).removeSuffix("/").lowercase()
        if (host.length > MAX_HOST || !host.endsWith(SUFFIX)) return null
        val labels = host.split('.')
        return if (labels.size >= 3 && labels.all(::validLabel)) SCHEME + host else null
    }

    /** The validated origin of a `soos://pair?origin=<percent-encoded origin>` link, or `null`. */
    fun fromLink(link: String): String? {
        if (link.length > LINK.length + MAX_LINK || !link.startsWith(LINK)) return null
        return decode(link.substring(LINK.length))?.let(::parse)
    }

    fun pairQuestion(origin: String) = "Pair with ${origin.removePrefix(SCHEME)}?"

    private fun validLabel(label: String) =
        label.length in 1..63 && !label.startsWith('-') && !label.endsWith('-') &&
            label.all { it in 'a'..'z' || it in '0'..'9' || it == '-' }

    /** Strict single percent-decoding of one parameter value (no `&`, `#` or `+` as a space). */
    private fun decode(value: String): String? {
        if (value.any { it < '!' || it > '~' || it == '&' || it == '#' }) return null
        val out = StringBuilder(value.length)
        var i = 0
        while (i < value.length) {
            if (value[i] == '%') {
                val high = value.getOrNull(i + 1)?.digitToIntOrNull(16) ?: return null
                val low = value.getOrNull(i + 2)?.digitToIntOrNull(16) ?: return null
                out.append((high * 16 + low).toChar())
                i += 3
            } else {
                out.append(value[i])
                i += 1
            }
        }
        return out.toString()
    }
}
