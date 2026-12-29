package dev.karyalabs.matty

import android.app.Activity
import android.app.KeyguardManager
import android.content.ActivityNotFoundException
import android.content.ClipboardManager
import android.content.Intent
import android.graphics.Bitmap
import android.graphics.Color
import android.graphics.pdf.PdfRenderer
import android.hardware.biometrics.BiometricManager.Authenticators.BIOMETRIC_WEAK
import android.hardware.biometrics.BiometricManager.Authenticators.DEVICE_CREDENTIAL
import android.hardware.biometrics.BiometricPrompt
import android.os.Build
import android.os.CancellationSignal
import android.os.ParcelFileDescriptor
import android.view.WindowManager.LayoutParams.FLAG_SECURE
import android.webkit.MimeTypeMap
import androidx.core.content.FileProvider
import io.flutter.plugin.common.BinaryMessenger
import io.flutter.plugin.common.MethodCall
import io.flutter.plugin.common.MethodChannel
import java.io.ByteArrayOutputStream
import java.io.File
import java.util.Locale
import java.util.concurrent.Executors

/** A provider of its own, so that no plugin's can take its place. */
class OpenedFiles : FileProvider()

/** What lib/guard.dart and lib/pdf.dart ask of the phone. */
class Guard(private val activity: Activity, messenger: BinaryMessenger) {
    /** Waits for the phone's own screen, on Android 10 and older. */
    private var asked: MethodChannel.Result? = null

    /** Whether only the app switcher must not show the app, on Android 12 and older. */
    private var coversAway = false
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
    fun returned(request: Int, result: Int): Boolean {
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

    /** Opens a file in the app that is for its kind. False when there is none. */
    private fun view(file: File): Boolean {
        val kind = MimeTypeMap.getSingleton()
            .getMimeTypeFromExtension(file.extension.lowercase(Locale.ROOT)) ?: "*/*"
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
    }
}
