package org.soos.remote

import android.app.Activity
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.graphics.drawable.Icon
import android.hardware.biometrics.BiometricManager.Authenticators
import android.hardware.biometrics.BiometricPrompt
import android.os.Build
import android.os.Bundle
import android.os.CancellationSignal
import android.os.SystemClock
import android.widget.LinearLayout
import android.widget.TextView
import androidx.annotation.RequiresApi
import java.security.GeneralSecurityException
import java.security.KeyStore
import java.security.PrivateKey
import java.security.Signature

/**
 * The owner's confirmation of a tap unlock (GitHub #684, `Docs/PROXIMITY_TAP_UNLOCK.md` section
 * 3). Not exported; opened only by the "Unlock <PC name>?" notification of [TapNotice], which
 * [ProximityService] shows while it holds a live challenge. It asks for the owner's biometric or
 * device credential through the framework `BiometricPrompt` with the signing key as its crypto
 * object (the key needs that authentication for every use), then signs the live challenge of
 * the same central and hands the answer to [ProximityService.tap]. Without the tap and a
 * successful authentication nothing is ever signed. Nothing is logged.
 */
class ProximityTapActivity : Activity() {
    private val cancel = CancellationSignal()
    private lateinit var status: TextView

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val layout = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            val pad = (24 * resources.displayMetrics.density).toInt()
            setPadding(pad, pad, pad, pad)
            filterTouchesWhenObscured = true
        }
        status = TextView(this).apply { textSize = 18f }
        layout.addView(status)
        setContentView(layout)
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.S) return done(EXPIRED_TEXT)
        val live = ProximityService.tap.live(SystemClock.elapsedRealtime()) ?: return done(EXPIRED_TEXT)
        prompt(live.source, TapLabel.title(Store(this).origin))
    }

    override fun onDestroy() {
        cancel.cancel()
        super.onDestroy()
    }

    @RequiresApi(Build.VERSION_CODES.S)
    private fun prompt(source: Any, title: String) {
        try {
            val signer = TapKey.signer()
            status.text = title
            BiometricPrompt.Builder(this)
                .setTitle(title)
                .setSubtitle(PROMPT_SUBTITLE)
                .setConfirmationRequired(true)
                .setAllowedAuthenticators(Authenticators.BIOMETRIC_STRONG or Authenticators.DEVICE_CREDENTIAL)
                .build()
                .authenticate(BiometricPrompt.CryptoObject(signer), cancel, mainExecutor, callback(source))
        } catch (_: GeneralSecurityException) {
            done(KEY_TEXT)
        } catch (_: RuntimeException) {
            // The Keystore or the prompt failed unexpectedly (a ProviderException, a StrongBox
            // quirk): nothing is signed, and the exchange is cleared so none of it is answered.
            ProximityService.tap.reset()
            TapNotice.cancel(this)
            done(FAILED_TEXT)
        }
    }

    private fun callback(source: Any) = object : BiometricPrompt.AuthenticationCallback() {
        override fun onAuthenticationSucceeded(result: BiometricPrompt.AuthenticationResult) {
            val signer = result.cryptoObject?.signature ?: return done(FAILED_TEXT)
            done(sign(signer, source))
        }

        override fun onAuthenticationError(errorCode: Int, errString: CharSequence) = done(CANCELLED_TEXT)
    }

    /** Signs the live challenge of [source], if there still is one; returns the text to show. */
    private fun sign(signer: Signature, source: Any): String {
        val now = SystemClock.elapsedRealtime()
        val live = ProximityService.tap.live(now)?.takeIf { it.source == source } ?: return EXPIRED_TEXT
        return try {
            signer.update(TapContract.message(live.challenge))
            val raw = DerSignature.toRaw(signer.sign())
            if (ProximityService.tap.answer(live, TapKey.publicPoint(), raw, SystemClock.elapsedRealtime())) {
                TapNotice.cancel(this)
                SENT_TEXT
            } else {
                EXPIRED_TEXT
            }
        } catch (_: GeneralSecurityException) {
            FAILED_TEXT
        } catch (_: RuntimeException) {
            // A Keystore ProviderException or a refused value: nothing is signed, the token runs on.
            FAILED_TEXT
        }
    }

    private fun done(text: String) {
        status.text = text
        status.postDelayed({ finish() }, CLOSE_DELAY_MS)
    }

    private companion object {
        const val CLOSE_DELAY_MS = 1_500L
        const val PROMPT_SUBTITLE = "soos tap unlock: only confirm if you are at your PC."
        const val SENT_TEXT = "Unlock sent to your PC."
        const val EXPIRED_TEXT = "The unlock request expired."
        const val CANCELLED_TEXT = "Not unlocked."
        const val FAILED_TEXT = "Not unlocked: signing failed."
        const val KEY_TEXT = "Not unlocked: this phone's key is missing. Turn the proximity token on " +
            "again and pair this phone once more with sudo soos-admin proximity pair."
    }
}

/**
 * The signing key of the tap (alias [TapContract.SIGNING_KEY_ALIAS], made by [ProximityService]).
 * The private key never leaves the Keystore: it is only handed to `Signature.initSign`, and the
 * Keystore refuses the signature unless the owner authenticated for this one use.
 */
private object TapKey {
    private const val KEYSTORE = "AndroidKeyStore"

    private fun store(): KeyStore = KeyStore.getInstance(KEYSTORE).apply { load(null) }

    fun signer(): Signature {
        val key = store().getKey(TapContract.SIGNING_KEY_ALIAS, null) as? PrivateKey
            ?: throw GeneralSecurityException("no tap key")
        return Signature.getInstance("SHA256withECDSA").apply { initSign(key) }
    }

    fun publicPoint(): ByteArray {
        val certificate = store().getCertificate(TapContract.SIGNING_KEY_ALIAS)
            ?: throw GeneralSecurityException("no tap key")
        return Sec1.uncompressedPoint(certificate.publicKey.encoded)
    }
}

/**
 * The "Unlock <PC name>?" notification: shown only while a live challenge exists (it times out
 * with the challenge and is cancelled when none is left), silent (a low-importance channel, so a
 * prompt never trains the owner to tap by habit), private on the lock screen, and its only
 * action opens [ProximityTapActivity] through an immutable intent.
 */
object TapNotice {
    private const val CHANNEL = "tap_unlock"
    private const val NOTIFICATION_ID = 3

    fun show(context: Context, title: String, remainingMs: Long) {
        val manager = context.getSystemService(NotificationManager::class.java) ?: return
        if (!manager.areNotificationsEnabled()) return
        manager.createNotificationChannel(
            NotificationChannel(CHANNEL, "Unlock requests", NotificationManager.IMPORTANCE_LOW),
        )
        val open = PendingIntent.getActivity(
            context, 1, Intent(context, ProximityTapActivity::class.java), PendingIntent.FLAG_IMMUTABLE,
        )
        val icon = Icon.createWithResource(context, R.drawable.ic_launcher_monochrome)
        val note = Notification.Builder(context, CHANNEL)
            .setSmallIcon(R.drawable.ic_launcher_monochrome)
            .setContentTitle(title)
            .setContentText("Tap Unlock, then confirm with your fingerprint or screen lock.")
            .setContentIntent(open)
            .addAction(Notification.Action.Builder(icon, "Unlock", open).build())
            .setVisibility(Notification.VISIBILITY_PRIVATE)
            .setOnlyAlertOnce(true)
            .setAutoCancel(true)
            .setTimeoutAfter(remainingMs)
            .build()
        try {
            manager.notify(NOTIFICATION_ID, note)
        } catch (_: RuntimeException) {
            // Notifications were turned off in between: nothing is shown, nothing is signed.
        }
    }

    fun cancel(context: Context) {
        context.getSystemService(NotificationManager::class.java)?.cancel(NOTIFICATION_ID)
    }
}
