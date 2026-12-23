package org.soos.remote

import android.Manifest
import android.annotation.SuppressLint
import android.app.Activity
import android.content.Context
import android.content.pm.PackageManager
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.ImageFormat
import android.graphics.Matrix
import android.graphics.Paint
import android.graphics.Path
import android.graphics.RectF
import android.graphics.SurfaceTexture
import android.hardware.camera2.CameraAccessException
import android.hardware.camera2.CameraCaptureSession
import android.hardware.camera2.CameraCharacteristics
import android.hardware.camera2.CameraDevice
import android.hardware.camera2.CameraManager
import android.hardware.camera2.CaptureRequest
import android.hardware.camera2.params.OutputConfiguration
import android.hardware.camera2.params.SessionConfiguration
import android.media.ImageReader
import android.os.Bundle
import android.os.Handler
import android.os.HandlerThread
import android.util.TypedValue
import android.view.Surface
import android.view.TextureView
import android.view.View
import android.view.WindowManager
import android.widget.Button
import android.widget.FrameLayout
import android.widget.LinearLayout
import android.widget.TextView

/**
 * The scan screen (GitHub #899): reads the pairing QR code with the camera and hands its text
 * back to `LinkActivity`. Not exported, started for a result only. The camera permission is
 * asked here, after the user tapped Scan; a refusal ends the screen. The camera is open only
 * while the screen is in front. A frame is a luma array in memory (and its inverted copy while
 * it is decoded as a QR code), overwritten by the next one: nothing is saved, sent or written
 * to a log.
 */
class ScanActivity : Activity() {
    private lateinit var preview: TextureView
    private lateinit var status: TextView
    private val thread = HandlerThread("scan").apply { start() }
    private val handler = Handler(thread.looper)

    // Main thread only.
    private var resumed = false
    private var texture: SurfaceTexture? = null
    private var wanted = false
    private var finished = false
    private var asked = false
    private var retried = false

    // Camera thread only (size is also read by the main thread).
    private var live = false
    private var opening = false
    private var ending = false
    private var target: SurfaceTexture? = null
    private var camera: CameraDevice? = null
    private var session: CameraCaptureSession? = null
    private var reader: ImageReader? = null
    private var surface: Surface? = null
    private var autofocus = false
    private var luma = ByteArray(0)

    @Volatile
    private var size = 0 to 0

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        val pad = (24 * resources.displayMetrics.density).toInt()
        val layout = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(pad, pad, pad, pad)
        }
        status = TextView(this).apply {
            textSize = 18f
            text = PairingText.SCAN
            setPadding(0, 0, 0, pad / 2)
        }
        preview = TextureView(this).apply { surfaceTextureListener = surfaceListener }
        // The viewfinder lies over the preview, at the same size.
        val stage = FrameLayout(this)
        stage.addView(
            preview,
            FrameLayout.LayoutParams(FrameLayout.LayoutParams.MATCH_PARENT, FrameLayout.LayoutParams.MATCH_PARENT),
        )
        stage.addView(
            ViewfinderView(this),
            FrameLayout.LayoutParams(FrameLayout.LayoutParams.MATCH_PARENT, FrameLayout.LayoutParams.MATCH_PARENT),
        )
        layout.addView(status)
        layout.addView(stage, LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, 0, 1f))
        layout.addView(
            Button(this).apply {
                text = PairingText.CANCEL
                isAllCaps = false
                setOnClickListener { finish() }
            },
        )
        setContentView(layout)
    }

    override fun onRequestPermissionsResult(requestCode: Int, permissions: Array<out String>, grantResults: IntArray) {
        super.onRequestPermissionsResult(requestCode, permissions, grantResults)
        if (requestCode != REQUEST) return
        when {
            granted() -> sync()
            // An interrupted request has no answer: the next time in front asks once more.
            grantResults.isEmpty() && !retried -> {
                retried = true
                asked = false
            }
            else -> end(RESULT_DENIED, null)
        }
    }

    override fun onResume() {
        super.onResume()
        resumed = true
        // Asked in front, once per screen: also after Android took a one-time grant back.
        if (!finished && !asked && !granted()) {
            asked = true
            requestPermissions(arrayOf(Manifest.permission.CAMERA), REQUEST)
        }
        sync()
    }

    override fun onPause() {
        resumed = false
        sync()
        super.onPause()
    }

    override fun onDestroy() {
        handler.post {
            ending = true
            close()
        }
        super.onDestroy()
    }

    private fun granted() = checkSelfPermission(Manifest.permission.CAMERA) == PackageManager.PERMISSION_GRANTED

    /** Main thread: the camera is open only in front, with the permission and a surface. */
    private fun sync() {
        val surfaceTexture = texture
        val want = resumed && !finished && surfaceTexture != null && granted()
        if (want == wanted) return
        wanted = want
        if (want && surfaceTexture != null) {
            val manager = getSystemService(CameraManager::class.java)
            handler.post { open(manager, surfaceTexture) }
        } else {
            handler.post(::close)
        }
    }

    /**
     * Main thread: one result, then the screen ends and the camera closes. The scanned text
     * goes to the pairing screen through process memory, never through the result intent.
     */
    private fun end(result: Int, text: String?) {
        if (finished) return
        finished = true
        ScanHandOff.put(text)
        setResult(result)
        sync()
        finish()
    }

    /** Main thread: turns the stretched preview into a centre crop. */
    private fun fit() {
        val (x, y) = ScanGeometry.crop(preview.width, preview.height, size.first, size.second)
        preview.setTransform(Matrix().apply { setScale(x, y, preview.width / 2f, preview.height / 2f) })
    }

    private val surfaceListener = object : TextureView.SurfaceTextureListener {
        override fun onSurfaceTextureAvailable(available: SurfaceTexture, width: Int, height: Int) {
            texture = available
            sync()
        }

        override fun onSurfaceTextureSizeChanged(changed: SurfaceTexture, width: Int, height: Int) = fit()

        override fun onSurfaceTextureDestroyed(destroyed: SurfaceTexture): Boolean {
            texture = null
            sync()
            return true
        }

        override fun onSurfaceTextureUpdated(updated: SurfaceTexture) = Unit
    }

    // Everything below runs on the camera thread.

    // sync() opens only with the permission granted; a revocation in between is a
    // SecurityException, handled as a camera failure.
    @SuppressLint("MissingPermission")
    private fun open(manager: CameraManager?, surfaceTexture: SurfaceTexture) {
        live = true
        target = surfaceTexture
        if (opening || camera != null) return
        try {
            val ids = manager?.cameraIdList ?: return fail()
            val id = ids.firstOrNull {
                manager.getCameraCharacteristics(it).get(CameraCharacteristics.LENS_FACING) ==
                    CameraCharacteristics.LENS_FACING_BACK
            } ?: ids.firstOrNull() ?: return fail()
            val traits = manager.getCameraCharacteristics(id)
            val sizes = traits.get(CameraCharacteristics.SCALER_STREAM_CONFIGURATION_MAP)
                ?.getOutputSizes(ImageFormat.YUV_420_888)
            size = ScanGeometry.pick(sizes.orEmpty().map { it.width to it.height }) ?: return fail()
            autofocus = traits.get(CameraCharacteristics.CONTROL_AF_AVAILABLE_MODES)
                ?.contains(CaptureRequest.CONTROL_AF_MODE_CONTINUOUS_PICTURE) == true
            opening = true
            manager.openCamera(id, deviceCallback, handler)
        } catch (_: CameraAccessException) {
            opening = false
            fail()
        } catch (_: RuntimeException) {
            opening = false
            fail()
        }
    }

    private val deviceCallback = object : CameraDevice.StateCallback() {
        override fun onOpened(opened: CameraDevice) {
            opening = false
            if (!live) {
                // The screen left the front while the camera was opening.
                opened.close()
                return quitWhenIdle()
            }
            camera = opened
            try {
                start(opened)
            } catch (_: CameraAccessException) {
                fail()
            } catch (_: RuntimeException) {
                fail()
            }
        }

        override fun onDisconnected(lost: CameraDevice) = lost(lost)

        override fun onError(lost: CameraDevice, error: Int) = lost(lost)
    }

    private fun lost(device: CameraDevice) {
        device.close()
        // A late callback of a device this screen already replaced changes nothing.
        if (camera != null && camera !== device) return
        opening = false
        camera = null
        if (live) fail() else quitWhenIdle()
    }

    /** One repeating preview request to the screen and to the frame reader; nothing is captured. */
    private fun start(opened: CameraDevice) {
        val (width, height) = size
        val surfaceTexture = target ?: return fail()
        surfaceTexture.setDefaultBufferSize(width, height)
        val view = Surface(surfaceTexture).also { surface = it }
        luma = ByteArray(width * height)
        val frames = ImageReader.newInstance(width, height, ImageFormat.YUV_420_888, 2).also { reader = it }
        frames.setOnImageAvailableListener(::onFrame, handler)
        val request = opened.createCaptureRequest(CameraDevice.TEMPLATE_PREVIEW).apply {
            addTarget(view)
            addTarget(frames.surface)
            if (autofocus) set(CaptureRequest.CONTROL_AF_MODE, CaptureRequest.CONTROL_AF_MODE_CONTINUOUS_PICTURE)
        }.build()
        val sessionCallback = object : CameraCaptureSession.StateCallback() {
            override fun onConfigured(configured: CameraCaptureSession) {
                if (!live || camera !== opened) return
                session = configured
                try {
                    configured.setRepeatingRequest(request, null, handler)
                    runOnUiThread(::fit)
                } catch (_: CameraAccessException) {
                    fail()
                } catch (_: RuntimeException) {
                    fail()
                }
            }

            override fun onConfigureFailed(failed: CameraCaptureSession) {
                if (live && camera === opened) fail()
            }
        }
        val outputs = listOf(OutputConfiguration(view), OutputConfiguration(frames.surface))
        opened.createCaptureSession(
            SessionConfiguration(SessionConfiguration.SESSION_REGULAR, outputs, { handler.post(it) }, sessionCallback),
        )
    }

    /** Decodes the newest frame; only a valid pairing code ends the screen. */
    private fun onFrame(source: ImageReader) {
        val (width, height) = size
        var copied = false
        try {
            val image = source.acquireLatestImage() ?: return
            try {
                val plane = image.planes[0]
                copied = live && plane.pixelStride == 1 && image.width == width && image.height == height &&
                    QrFrame.copyLuma(plane.buffer, plane.rowStride, width, height, luma)
            } finally {
                // Back to the camera before the decoding, so the preview never waits for it.
                image.close()
            }
        } catch (_: RuntimeException) {
            // A reader or image closed under us: no frame.
            return
        }
        if (!copied) return
        val scanned = QrFrame.decode(luma, width, height) ?: return
        val valid = PairingInput.fromQr(scanned) != null
        if (valid) live = false
        runOnUiThread { if (valid) end(RESULT_OK, scanned) else status.text = PairingText.NOT_PAIRING_CODE }
    }

    private fun fail() {
        close()
        runOnUiThread { end(RESULT_FAILED, null) }
    }

    /** Releases the camera and wipes the frame buffer. */
    private fun close() {
        live = false
        session?.close()
        session = null
        camera?.close()
        camera = null
        reader?.close()
        reader = null
        surface?.release()
        surface = null
        target = null
        luma.fill(0)
        quitWhenIdle()
    }

    /** The thread ends once the screen is destroyed and no open is pending. */
    private fun quitWhenIdle() {
        if (ending && !opening) thread.quitSafely()
    }

    companion object {
        const val RESULT_DENIED = RESULT_FIRST_USER
        const val RESULT_FAILED = RESULT_FIRST_USER + 1
        private const val REQUEST = 1
    }
}

/**
 * The steady viewfinder over the preview: the outside of a rounded square dimmed, its edge, and
 * one hint line below it. Geometry from `ScanGeometry`, recomputed from the view size at every
 * draw, so a rotation or a foldable's resize redraws it in place. A guide only: the whole
 * camera frame is still decoded. Draws no camera pixel and takes no touch.
 */
private class ViewfinderView(context: Context) : View(context) {
    private val shade = Paint(Paint.ANTI_ALIAS_FLAG).apply { color = Color.argb(SHADE_ALPHA, 0, 0, 0) }
    private val edge = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        style = Paint.Style.STROKE
        strokeWidth = EDGE_DP * resources.displayMetrics.density
        color = Color.WHITE
    }
    private val label = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        color = Color.WHITE
        textAlign = Paint.Align.CENTER
    }
    private val preferred = TypedValue.applyDimension(TypedValue.COMPLEX_UNIT_SP, HINT_SP, resources.displayMetrics)
    private val outside = Path()
    private val square = RectF()

    init {
        contentDescription = PairingText.SCAN_PROMPT
    }

    override fun onDraw(canvas: Canvas) {
        super.onDraw(canvas)
        val box = ScanGeometry.viewfinder(width, height) ?: return
        val radius = box.radius.toFloat()
        square.set(box.left.toFloat(), box.top.toFloat(), box.right.toFloat(), box.bottom.toFloat())
        outside.rewind()
        outside.fillType = Path.FillType.EVEN_ODD
        outside.addRect(0f, 0f, width.toFloat(), height.toFloat(), Path.Direction.CW)
        outside.addRoundRect(square, radius, radius, Path.Direction.CW)
        canvas.drawPath(outside, shade)
        canvas.drawRoundRect(square, radius, radius, edge)
        label.textSize = preferred
        val measured = label.measureText(PairingText.SCAN_PROMPT)
        val size = ScanGeometry.hintSize(preferred, measured, width, height - box.bottom)
        if (size < 1f) return
        label.textSize = size
        val baseline = box.hintCentre - (label.ascent() + label.descent()) / 2
        canvas.drawText(PairingText.SCAN_PROMPT, width / 2f, baseline, label)
    }

    private companion object {
        const val SHADE_ALPHA = 153
        const val EDGE_DP = 3f
        const val HINT_SP = 16f
    }
}
