package org.soos.remote

import android.content.Intent
import android.net.Uri
import android.os.Bundle
import com.google.androidbrowserhelper.trusted.LauncherActivity

/**
 * The launcher (GitHub #735): opens the web app of the paired PC as a Trusted Web Activity, or
 * as a Custom Tab when Chrome cannot verify the site. The URL is only ever the stored origin,
 * validated again; without one the pairing screen opens instead and nothing is launched.
 */
class Launcher : LauncherActivity() {
    private val origin by lazy { OriginPolicy.parse(Store(this).origin.orEmpty()) }

    override fun onCreate(savedInstanceState: Bundle?) {
        if (origin == null) {
            startActivity(Intent(this, LinkActivity::class.java))
            // A finishing activity launches nothing (LauncherActivity checks isFinishing).
            finish()
        }
        super.onCreate(savedInstanceState)
    }

    override fun getLaunchingUrl(): Uri = Uri.parse(origin.orEmpty())
}
