package dev.karyalabs.matty

import android.app.Activity
import android.app.KeyguardManager
import android.content.ActivityNotFoundException
import android.content.ClipboardManager
import android.content.ContentValues
import android.content.Intent
import android.graphics.Bitmap
import android.graphics.Color
import android.graphics.pdf.PdfRenderer
import android.hardware.biometrics.BiometricManager.Authenticators.BIOMETRIC_WEAK
import android.hardware.biometrics.BiometricManager.Authenticators.DEVICE_CREDENTIAL
import android.hardware.biometrics.BiometricPrompt
import android.net.Uri
import android.os.Build
import android.os.CancellationSignal
import android.os.Environment
import android.os.ParcelFileDescriptor
import android.provider.MediaStore
import android.view.WindowManager.LayoutParams.FLAG_SECURE
import android.webkit.MimeTypeMap
import androidx.core.content.FileProvider
import io.flutter.plugin.common.BinaryMessenger
import io.flutter.plugin.common.MethodCall
import io.flutter.plugin.common.MethodChannel
import java.io.ByteArrayOutputStream
import java.io.File
import java.io.IOException
import java.util.Locale
import java.util.concurrent.Executors
import kotlin.concurrent.thread

/** A provider of its own, so that no plugin's can take its place. */
class OpenedFiles : FileProvider()

/** What lib/guard.dart and lib/pdf.dart ask of the phone. */
class Guard(private val activity: Activity, messenger: BinaryMessenger) {
    /** Waits for the phone's own screen, on Android 10 and older. */
    private var asked: MethodChannel.Result? = null

    /** Whether only the app switcher must not show the app, on Android 12 and older. */
    private var coversAway = false

    /** Whether the screen may not be in pictures. */
    private var hides = false

    /** The video on screen. */
    private var playing: File? = null

    /** The file that waits for a place, on Android 9 and older. */
    private var saving: Pair<File, MethodChannel.Result>? = null
    private val drawing = Executors.newSingleThreadExecutor()

    init {
        MethodChannel(messenger, "matty/guard").setMethodCallHandler(::handle)
    }

    private fun handle(call: MethodCall, answer: MethodChannel.Result) {
        val path = call.argument<String>("path").orEmpty()
        when (call.method) {
            "screen" -> {
                val hide = call.argument<Boolean>("hide") == true
                val cover = call.argument<Boolean>("cover") == true
                hides = hide || cover
                activity.window.setFlags(if (hide) FLAG_SECURE else 0, FLAG_SECURE)
                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                    activity.setRecentsScreenshotEnabled(!hide && !cover)
                } else {
                    coversAway = cover && !hide
                }
                answer.success(null)
            }
            "uncover", "close" -> answer.success(null)
            "unlock" -> unlock(call.argument<String>("reason").orEmpty(), answer)
            "trusted" -> answer.success(!isRooted())
            "view" -> answer.success(view(File(path)))
            "save" -> save(File(path), answer)
            "pages" -> draw(answer) { shapes(path) }
            "page" -> draw(answer) {
                page(path, call.argument<Int>("index") ?: 0, call.argument<Double>("width") ?: 0.0)
            }
            "hasPicture" ->
                answer.success(clipboard.primaryClipDescription?.hasMimeType("image/*") == true)
            "picture" -> draw(answer) { copiedPicture() }
            else -> answer.notImplemented()
        }
    }

    private val clipboard get() = activity.getSystemService(ClipboardManager::class.java)

    /** Keeps the copied picture as a file. */
    private fun copiedPicture(): String? {
        val address = clipboard.primaryClip?.getItemAt(0)?.uri ?: return null
        val type = activity.contentResolver.getType(address)
        val kind = MimeTypeMap.getSingleton().getExtensionFromMimeType(type) ?: return null
        val file = File(activity.cacheDir, "${System.currentTimeMillis()}.$kind")
        activity.contentResolver.openInputStream(address)?.use { from ->
            file.outputStream().use(from::copyTo)
        } ?: return null
        return file.path
    }

    /** Older Androids can only hide an app altogether, so that lasts while it is away. */
    fun left(isAway: Boolean) {
        if (coversAway) activity.window.setFlags(if (isAway) FLAG_SECURE else 0, FLAG_SECURE)
    }

    /** `open`, `canceled`, or `unsecured` when the phone has no screen lock. */
    private fun unlock(reason: String, answer: MethodChannel.Result) {
        val keyguard = activity.getSystemService(KeyguardManager::class.java)
        if (!keyguard.isDeviceSecure) return answer.success("unsecured")
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.R) {
            @Suppress("DEPRECATION")
            val screen = keyguard.createConfirmDeviceCredentialIntent(reason, null)
                ?: return answer.success("unsecured")
            asked?.success("canceled")
            asked = answer
            @Suppress("DEPRECATION")
            activity.startActivityForResult(screen, REQUEST)
            return
        }
        val told = object : BiometricPrompt.AuthenticationCallback() {
            override fun onAuthenticationSucceeded(result: BiometricPrompt.AuthenticationResult) =
                answer.success("open")

            // A finger that does not match is asked for again, and only
            // giving up ends it.
            override fun onAuthenticationError(code: Int, message: CharSequence) =
                answer.success(
                    if (code == BiometricPrompt.BIOMETRIC_ERROR_LOCKOUT) "failed" else "canceled"
                )
        }
        BiometricPrompt.Builder(activity)
            .setTitle(reason)
            .setAllowedAuthenticators(BIOMETRIC_WEAK or DEVICE_CREDENTIAL)
            .build()
            .authenticate(CancellationSignal(), activity.mainExecutor, told)
    }

    /** Whether the answer was for this. */
    fun returned(request: Int, result: Int, data: Intent?): Boolean {
        if (request == PLAY) {
            // Android cannot play it. Another app may.
            if (result == Activity.RESULT_FIRST_USER) playing?.let(::viewElsewhere)
            playing = null
            return true
        }
        if (request == SAVE) {
            val (file, answer) = saving ?: return true
            saving = null
            val place = data?.data
            if (result != Activity.RESULT_OK || place == null) answer.success("canceled")
            else copy(file, answer) { place }
            return true
        }
        if (request != REQUEST) return false
        asked?.success(if (result == Activity.RESULT_OK) "open" else "canceled")
        asked = null
        return true
    }

    /** What rooting a phone leaves behind. */
    private fun isRooted(): Boolean {
        if (Build.TAGS?.contains("test-keys") == true) return true
        val folders = listOf(
            "/sbin", "/system/bin", "/system/xbin", "/system/sd/xbin", "/system/bin/failsafe",
            "/data/local", "/data/local/bin", "/data/local/xbin", "/su/bin",
        )
        return File("/system/app/Superuser.apk").exists() ||
            folders.any { File(it, "su").exists() }
    }

    private fun kind(file: File): String? = MimeTypeMap.getSingleton()
        .getMimeTypeFromExtension(file.extension.lowercase(Locale.ROOT))

    /**
     * Puts a file in the phone's Downloads: `saved`, `canceled` or `failed`.
     * Android 9 and older would want a permission for that, and ask where
     * instead.
     */
    private fun save(file: File, answer: MethodChannel.Result) {
        val kind = kind(file) ?: "application/octet-stream"
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            val about = ContentValues().apply {
                put(MediaStore.MediaColumns.DISPLAY_NAME, file.name)
                put(MediaStore.MediaColumns.MIME_TYPE, kind)
                put(MediaStore.MediaColumns.RELATIVE_PATH, Environment.DIRECTORY_DOWNLOADS)
                // Out of sight until all of it is there.
                put(MediaStore.MediaColumns.IS_PENDING, 1)
            }
            val files = activity.contentResolver
            copy(file, answer) {
                files.insert(MediaStore.Downloads.EXTERNAL_CONTENT_URI, about)
            }
            return
        }
        val screen = Intent(Intent.ACTION_CREATE_DOCUMENT)
            .addCategory(Intent.CATEGORY_OPENABLE)
            .setType(kind)
            .putExtra(Intent.EXTRA_TITLE, file.name)
        saving?.second?.success("canceled")
        saving = file to answer
        try {
            @Suppress("DEPRECATION")
            activity.startActivityForResult(screen, SAVE)
        } catch (_: ActivityNotFoundException) {
            saving = null
            answer.success("failed")
        }
    }

    /** Copies a file to the place that [make] gives, and tells how it went. */
    private fun copy(file: File, answer: MethodChannel.Result, make: () -> Uri?) = thread {
        val files = activity.contentResolver
        var place: Uri? = null
        val isSaved = try {
            place = make() ?: throw IOException("no place for it")
            val output = files.openOutputStream(place) ?: throw IOException("no file")
            output.use { to -> file.inputStream().use { it.copyTo(to) } }
            if (place.authority == MediaStore.AUTHORITY) {
                val done = ContentValues().apply { put(MediaStore.MediaColumns.IS_PENDING, 0) }
                files.update(place, done, null, null)
            }
            true
        } catch (_: IOException) {
            false
        } catch (_: RuntimeException) {
            // Such as a SecurityException, or whatever broke in the other app.
            false
        }
        if (!isSaved && place?.authority == MediaStore.AUTHORITY) {
            runCatching { files.delete(place, null, null) }
        }
        activity.runOnUiThread { answer.success(if (isSaved) "saved" else "failed") }
    }

    /** Plays a video here, and opens anything else in the app that is for its kind. */
    private fun view(file: File): Boolean {
        if (kind(file)?.startsWith("video/") != true) return viewElsewhere(file)
        playing = file
        val screen = Intent(activity, VideoActivity::class.java)
            .putExtra(VideoActivity.PATH, file.path)
            .putExtra(VideoActivity.SECRET, hides)
        @Suppress("DEPRECATION")
        activity.startActivityForResult(screen, PLAY)
        return true
    }

    /** False when there is no app for it. */
    private fun viewElsewhere(file: File): Boolean {
        val kind = kind(file) ?: "*/*"
        val address =
            FileProvider.getUriForFile(activity, "${activity.packageName}.opened", file)
        val intent = Intent(Intent.ACTION_VIEW)
            .setDataAndType(address, kind)
            .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
        return try {
            activity.startActivity(intent)
            true
        } catch (_: ActivityNotFoundException) {
            false
        }
    }

    private fun draw(answer: MethodChannel.Result, make: () -> Any?) = drawing.execute {
        // One it cannot read, or that needs a password.
        val made = runCatching(make).getOrNull()
        activity.runOnUiThread { answer.success(made) }
    }

    private fun <T> open(path: String, use: (PdfRenderer) -> T): T =
        ParcelFileDescriptor.open(File(path), ParcelFileDescriptor.MODE_READ_ONLY).use { file ->
            PdfRenderer(file).use(use)
        }

    /** The shape of each page, as its height for a width of 1. */
    private fun shapes(path: String): List<Double> = open(path) { document ->
        List(document.pageCount) { index ->
            document.openPage(index).use { it.height.toDouble() / it.width }
        }
    }

    /** A page as a picture so many pixels wide. */
    private fun page(path: String, index: Int, width: Double): ByteArray = open(path) { document ->
        document.openPage(index).use { page ->
            val height = (width * page.height / page.width).toInt()
            val picture = Bitmap.createBitmap(width.toInt(), height, Bitmap.Config.ARGB_8888)
            picture.eraseColor(Color.WHITE)
            page.render(picture, null, null, PdfRenderer.Page.RENDER_MODE_FOR_DISPLAY)
            ByteArrayOutputStream().also { picture.compress(Bitmap.CompressFormat.PNG, 100, it) }
                .toByteArray()
        }
    }

    private companion object {
        const val REQUEST = 0x6d61
        const val SAVE = 0x6d62
        const val PLAY = 0x6d63
    }
}
