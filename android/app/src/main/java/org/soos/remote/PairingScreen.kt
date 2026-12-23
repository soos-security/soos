package org.soos.remote

import android.app.Activity
import android.text.InputFilter
import android.text.InputType
import android.view.View
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputMethodManager
import android.widget.Button
import android.widget.EditText
import android.widget.LinearLayout
import android.widget.TextView

/**
 * The unpaired screen (GitHub #899): numbered steps, the Scan button, one message line and the
 * typed PC address. It stores nothing: a valid address only reaches the confirmation of
 * `LinkActivity`, an invalid one a fixed message.
 */
object PairingScreen {
    fun show(
        activity: Activity,
        layout: LinearLayout,
        note: String?,
        onScan: () -> Unit,
        onTarget: (PairingTarget) -> Unit,
    ) {
        val gap = (16 * activity.resources.displayMetrics.density).toInt()
        fun line(content: String, size: Float) = TextView(activity).apply {
            textSize = size
            text = content
            setPadding(0, 0, 0, gap)
        }
        fun button(label: String, onTap: () -> Unit) = Button(activity).apply {
            text = label
            isAllCaps = false
            filterTouchesWhenObscured = true
            setOnClickListener { onTap() }
        }
        val message = line(note.orEmpty(), 16f).apply {
            visibility = if (note == null) View.GONE else View.VISIBLE
        }
        val address = EditText(activity).apply {
            hint = PairingText.ADDRESS_HINT
            inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_URI or
                InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS
            imeOptions = EditorInfo.IME_ACTION_DONE
            filters = arrayOf(InputFilter.LengthFilter(2 * PairingInput.MAX_TYPED))
            importantForAutofill = View.IMPORTANT_FOR_AUTOFILL_NO
        }
        layout.removeAllViews()
        layout.addView(line(PairingText.STEPS, 18f))
        layout.addView(button(PairingText.SCAN, onScan))
        layout.addView(line(PairingText.CAMERA_APP, 14f))
        layout.addView(message)
        layout.addView(line(PairingText.ADDRESS_LABEL, 16f))
        layout.addView(address)
        layout.addView(
            button(PairingText.CONTINUE) {
                val origin = PairingInput.fromTyped(address.text.toString())
                if (origin == null) {
                    message.text = PairingText.ADDRESS_INVALID
                    message.visibility = View.VISIBLE
                } else {
                    activity.getSystemService(InputMethodManager::class.java)
                        ?.hideSoftInputFromWindow(address.windowToken, 0)
                    onTarget(PairingTarget(origin, null))
                }
            },
        )
    }
}
