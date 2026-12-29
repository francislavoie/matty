package dev.karyalabs.matty

import android.app.Activity
import android.media.AudioAttributes
import android.media.AudioFocusRequest
import android.media.AudioManager
import android.media.MediaPlayer
import android.os.Build
import io.flutter.plugin.common.BinaryMessenger
import io.flutter.plugin.common.MethodCall
import io.flutter.plugin.common.MethodChannel
import java.io.IOException

/** Plays the audio file lib/audio.dart asks for, one at a time. */
class Sound(activity: Activity, messenger: BinaryMessenger) {
    private val audio = activity.getSystemService(AudioManager::class.java)
    private var player: MediaPlayer? = null
    private val kind = AudioAttributes.Builder()
        .setUsage(AudioAttributes.USAGE_MEDIA)
        .setContentType(AudioAttributes.CONTENT_TYPE_MUSIC)
        .build()

    /** What else was playing waits meanwhile. A call or other music stops this. */
    private val focus = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
        AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN_TRANSIENT)
            .setAudioAttributes(kind)
            .setOnAudioFocusChangeListener { if (it < 0) player?.pause() }
            .build()
    } else {
        null
    }

    init {
        MethodChannel(messenger, "matty/sound").setMethodCallHandler(::handle)
    }

    private fun handle(call: MethodCall, answer: MethodChannel.Result) {
        val at = call.argument<Int>("at")
        when (call.method) {
            "open" -> open(call.argument<String>("path").orEmpty(), answer)
            "play" -> {
                at?.let { player?.seekTo(it) }
                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
                    audio.requestAudioFocus(focus!!)
                }
                player?.start()
                answer.success(player != null)
            }
            "seek" -> {
                at?.let { player?.seekTo(it) }
                answer.success(null)
            }
            "pause" -> {
                player?.takeIf { it.isPlaying }?.pause()
                leave()
                answer.success(null)
            }
            // Nothing once it stopped: at its end, or for a call.
            "at" -> answer.success(player?.takeIf { it.isPlaying }?.currentPosition)
            else -> answer.notImplemented()
        }
    }

    private fun leave() {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) audio.abandonAudioFocusRequest(focus!!)
    }

    /** Answers how long it is, or nothing when the phone cannot play it. */
    private fun open(path: String, answer: MethodChannel.Result) {
        close()
        val opened = MediaPlayer()
        player = opened
        opened.setAudioAttributes(kind)
        opened.setOnPreparedListener { answer.success(it.duration) }
        opened.setOnErrorListener { _, _, _ ->
            // It can also fail later, when there is nobody left to answer.
            if (player === opened) {
                player = null
                opened.release()
                runCatching { answer.success(null) }
            }
            true
        }
        try {
            opened.setDataSource(path)
            opened.prepareAsync()
        } catch (_: IOException) {
            close()
            answer.success(null)
        }
    }

    fun close() {
        leave()
        player?.release()
        player = null
    }
}
