package org.soos.remote

import android.Manifest
import android.app.Activity
import android.content.Intent
import android.os.Build
import android.os.Bundle
import android.widget.Button
import android.widget.CheckBox
import android.widget.LinearLayout
import android.widget.TextView

/**
 * The `soos://pair?origin=<origin>` handler (GitHub #735, spec §3.1 step 4): shows the host and
 * stores the origin only when the user taps Pair. Opened without a link, it asks to scan.
 */
class LinkActivity : Activity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val link = if (intent.action == Intent.ACTION_VIEW) intent.dataString else null
        val origin = link?.let(OriginPolicy::fromLink)
        val layout = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            val pad = (24 * resources.displayMetrics.density).toInt()
            setPadding(pad, pad, pad, pad)
        }
        val text = TextView(this).apply { textSize = 18f }
        layout.addView(text)
        setContentView(layout)
        if (origin == null) {
            text.text = if (link == null) SCAN_TEXT else INVALID_TEXT
            return
        }
        text.text = OriginPolicy.pairQuestion(origin)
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
                store.origin = origin
                store.heartbeat = alert.isChecked
                store.tracker = ReachabilityTracker()
                if (alert.isChecked) Heartbeat.schedule(this@LinkActivity) else Heartbeat.cancel(this@LinkActivity)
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
        const val SCAN_TEXT = "Scan the QR code shown by soos-remote phone on your PC."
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
