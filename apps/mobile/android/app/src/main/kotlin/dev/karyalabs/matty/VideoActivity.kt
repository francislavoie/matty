package dev.karyalabs.matty

import android.app.Activity
import android.graphics.Color
import android.os.Bundle
import android.view.Gravity
import android.view.ViewGroup.LayoutParams.MATCH_PARENT
import android.view.ViewGroup.LayoutParams.WRAP_CONTENT
import android.view.WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON
import android.view.WindowManager.LayoutParams.FLAG_SECURE
import android.widget.FrameLayout
import android.widget.MediaController
import android.widget.VideoView

/**
 * Plays a video that is on the phone. It closes when the app is left, so that
 * nothing stays over the lock of a server that asks for one.
 */
class VideoActivity : Activity() {
    private lateinit var video: VideoView

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val path = intent.getStringExtra(PATH) ?: return finish()
        window.addFlags(FLAG_KEEP_SCREEN_ON)
        if (intent.getBooleanExtra(SECRET, false)) window.addFlags(FLAG_SECURE)
        video = VideoView(this)
        val frame = FrameLayout(this)
        frame.setBackgroundColor(Color.BLACK)
        // The buttons stay clear of Android's own.
        frame.fitsSystemWindows = true
        frame.addView(video, FrameLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT, Gravity.CENTER))
        setContentView(frame)
        val buttons = MediaController(this)
        buttons.setAnchorView(frame)
        video.setMediaController(buttons)
        video.setOnPreparedListener {
            video.start()
            buttons.show()
        }
        // Android does not know every kind. Another app may.
        video.setOnErrorListener { _, _, _ ->
            setResult(RESULT_FIRST_USER)
            finish()
            true
        }
        video.setVideoPath(path)
    }

    override fun onStop() {
        super.onStop()
        finish()
    }

    companion object {
        const val PATH = "path"
        const val SECRET = "secret"
    }
}
