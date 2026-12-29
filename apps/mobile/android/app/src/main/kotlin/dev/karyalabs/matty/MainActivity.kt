package dev.karyalabs.matty

import android.content.Context
import android.content.Intent
import android.os.Build
import android.os.Bundle
import io.flutter.embedding.android.FlutterActivity
import io.flutter.embedding.engine.FlutterEngine

class MainActivity : FlutterActivity() {
    private var shareIn: ShareIn? = null
    private var guard: Guard? = null
    private var sound: Sound? = null
    private var notifications: Notifications? = null

    override fun onCreate(savedInstanceState: Bundle?) {
        System.loadLibrary("matty_mobile")
        prepareHttps(applicationContext)
        // The link that opened the app is not followed again when Android brings
        // the app back, nor is what was shared.
        val isBack = intent.flags and Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY != 0
        if (isBack || savedInstanceState != null) intent = Intent(Intent.ACTION_MAIN)
        super.onCreate(savedInstanceState)
        // Android would fade its launch screen out, and the mark on it would
        // blink: the app has drawn the same one behind it by then.
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            splashScreen.setOnExitAnimationListener { it.remove() }
        }
    }

    override fun configureFlutterEngine(engine: FlutterEngine) {
        super.configureFlutterEngine(engine)
        shareIn = ShareIn(applicationContext, engine.dartExecutor.binaryMessenger)
            .apply { arrived(intent) }
        guard = Guard(this, engine.dartExecutor.binaryMessenger)
        sound = Sound(this, engine.dartExecutor.binaryMessenger)
        notifications = Notifications(this, engine.dartExecutor.binaryMessenger)
            .apply { arrived(intent) }
    }

    override fun cleanUpFlutterEngine(engine: FlutterEngine) {
        sound?.close()
        notifications?.close()
        notifications = null
        super.cleanUpFlutterEngine(engine)
    }

    override fun onPause() {
        guard?.left(true)
        notifications?.isVisible = false
        super.onPause()
    }

    override fun onResume() {
        super.onResume()
        guard?.left(false)
        notifications?.isVisible = true
    }

    @Deprecated("Older Androids ask for the screen lock, and where to save, this way.")
    override fun onActivityResult(request: Int, result: Int, data: Intent?) {
        if (guard?.returned(request, result, data) == true) return
        @Suppress("DEPRECATION")
        super.onActivityResult(request, result, data)
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        shareIn?.arrived(intent)
        notifications?.arrived(intent)
    }

    /** In crates/matty-mobile/src/android.rs. */
    private external fun prepareHttps(context: Context)
}
