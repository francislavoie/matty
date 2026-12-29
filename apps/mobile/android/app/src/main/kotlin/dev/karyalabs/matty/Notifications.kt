package dev.karyalabs.matty

import android.Manifest.permission.POST_NOTIFICATIONS
import android.app.Activity
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager.PERMISSION_GRANTED
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.provider.Settings
import androidx.core.app.NotificationChannelCompat
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationCompat.MessagingStyle
import androidx.core.app.NotificationManagerCompat
import androidx.core.app.Person
import androidx.core.app.RemoteInput
import io.flutter.plugin.common.BinaryMessenger
import io.flutter.plugin.common.MethodCall
import io.flutter.plugin.common.MethodChannel
import java.util.Collections
import org.json.JSONArray
import org.json.JSONObject

/**
 * What lib/notifications.dart asks of the phone, and what it hears back. The
 * app itself notifies while it runs. Push.kt has what servers send.
 */
class Notifications(private val activity: Activity, messenger: BinaryMessenger) {
    private val channel = MethodChannel(messenger, "matty/notifications")
    private val shown = Shown(activity.applicationContext)
    private val push = Push(activity.applicationContext)

    /** What the app was last told that Google calls it. */
    private var token: String? = null

    /** The one the user tapped, until the app takes it. */
    private var tapped: Map<String, String>? = null

    /** The account and the channel on screen, which stay quiet. */
    @Volatile
    private var showing: Map<String, String> = emptyMap()

    /** Whether the app is on screen. */
    @Volatile
    var isVisible = false

    /** Told once the app has done what a notification's button asked. */
    private val waiting = mutableListOf<() -> Unit>()

    init {
        live = this
        channel.setMethodCallHandler(::handle)
    }

    fun close() {
        if (live === this) live = null
        channel.setMethodCallHandler(null)
        finish()
    }

    private fun handle(call: MethodCall, answer: MethodChannel.Result) {
        @Suppress("UNCHECKED_CAST")
        val given = call.arguments as? Map<String, Any?> ?: emptyMap()
        when (call.method) {
            "register" -> {
                ask()
                register(answer)
            }
            // Null in a build without Google's service, which no server reaches.
            "app" -> answer.success(
                if (push.isSetUp) mapOf("platform" to "android", "app" to activity.packageName)
                else null
            )
            "key" -> answer.success((given["account"] as? String)?.let(push::key))
            "ask" -> {
                ask()
                answer.success(null)
            }
            "notify" -> {
                val about = Shown.KEYS.associateWith { given[it] as? String ?: "" }
                if (!isShowing(about)) shown.show(given, about)
                answer.success(null)
            }
            "refused" -> answer.success(isRefused())
            "settings" -> {
                openSettings()
                answer.success(null)
            }
            "accounts" -> {
                val keys = (given["keys"] as? List<*>).orEmpty()
                push.keep(keys)
                shown.remove { it["account"] !in keys }
                answer.success(null)
            }
            "tapped" -> {
                answer.success(tapped)
                tapped = null
            }
            "showing" -> {
                showing = given.mapValues { it.value as? String ?: "" }
                shown.remove { Shown.agree(showing, it) }
                answer.success(null)
            }
            "over" -> {
                val place = given.mapValues { it.value as? String ?: "" }
                shown.remove { Shown.agree(place, it) }
                answer.success(null)
            }
            "asked" -> answer.success(Asked(activity).take())
            "done" -> {
                finish()
                answer.success(null)
            }
            "unregister" -> {
                push.forget()
                answer.success(null)
            }
            // What counts on the app's icon is up to the launcher.
            "badge" -> answer.success(null)
            else -> answer.notImplemented()
        }
    }

    /** Null when Google does not answer, or not soon. */
    private fun register(answer: MethodChannel.Result) {
        var isOver = false
        fun tell(token: String?) {
            if (isOver) return
            isOver = true
            this.token = token
            answer.success(
                token?.let {
                    mapOf(
                        "token" to it,
                        "sandbox" to false,
                        "platform" to "android",
                        "app" to activity.packageName,
                    )
                }
            )
        }
        push.token(::tell)
        if (!isOver) Handler(Looper.getMainLooper()).postDelayed({ tell(null) }, 10_000)
    }

    /** The app was opened by [intent], which may be a notification's. */
    fun arrived(intent: Intent) {
        tapped = Shown.about(intent) ?: return
        channel.invokeMethod("tapped", null)
    }

    /** A notification's button was used. The app takes what it asked. */
    private fun heard(done: () -> Unit) {
        waiting += done
        channel.invokeMethod("asked", null)
    }

    private fun finish() {
        waiting.forEach { it() }
        waiting.clear()
    }

    private val mayAsk
        get() = Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU &&
            activity.checkSelfPermission(POST_NOTIFICATIONS) != PERMISSION_GRANTED

    /** Once only. Android itself would ask someone who said no again. */
    private fun ask() {
        val kept = Asked.kept(activity)
        if (!mayAsk || kept.getBoolean(PERMISSION, false)) return
        kept.edit().putBoolean(PERMISSION, true).apply()
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            activity.requestPermissions(arrayOf(POST_NOTIFICATIONS), REQUEST)
        }
    }

    private fun isRefused(): Boolean {
        if (mayAsk && !Asked.kept(activity).getBoolean(PERMISSION, false)) return false
        return !NotificationManagerCompat.from(activity).areNotificationsEnabled()
    }

    private fun openSettings() {
        val intent = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            Intent(Settings.ACTION_APP_NOTIFICATION_SETTINGS)
                .putExtra(Settings.EXTRA_APP_PACKAGE, activity.packageName)
        } else {
            Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS)
                .setData(Uri.fromParts("package", activity.packageName, null))
        }
        activity.startActivity(intent)
    }

    companion object {
        private const val REQUEST = 0x6e6f
        private const val PERMISSION = "permission"

        @Volatile
        private var live: Notifications? = null

        /** False when the app is not running. */
        fun hear(done: () -> Unit): Boolean = live?.heard(done) != null

        /** Whether the user is looking at the conversation. */
        fun isShowing(about: Map<String, String>): Boolean =
            live?.let { it.isVisible && Shown.agree(it.showing, about) } == true

        /** Google calls the app something else now, which servers have to hear. */
        fun renewed(token: String) {
            Handler(Looper.getMainLooper()).post {
                live?.run { if (token != this.token) channel.invokeMethod("renewed", null) }
            }
        }
    }
}

/** What the user asked in notifications, until the app takes it. */
class Asked(context: Context) {
    private val kept = kept(context)

    @Synchronized
    fun add(asked: Map<String, String>) {
        val all = JSONArray(kept.getString(ALL, "[]")).put(JSONObject(asked))
        kept.edit().putString(ALL, all.toString()).commit()
    }

    @Synchronized
    fun take(): List<Map<String, String>> {
        val all = JSONArray(kept.getString(ALL, "[]"))
        kept.edit().remove(ALL).commit()
        return List(all.length()) { index ->
            val asked = all.getJSONObject(index)
            asked.keys().asSequence().associateWith(asked::getString)
        }
    }

    companion object {
        private const val ALL = "asked"

        fun kept(context: Context) =
            context.getSharedPreferences("notifications", Context.MODE_PRIVATE)
    }
}

/** Hears a notification's buttons, also when the app is not running. */
class NotificationAnswers : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        val about = Shown.about(intent) ?: return
        val text = RemoteInput.getResultsFromIntent(intent)
            ?.getCharSequence(Shown.REPLY)?.toString()?.trim()
        if (intent.action == Shown.REPLY && text.isNullOrEmpty()) return
        Asked(context).add(about + mapOf("text" to text.orEmpty()))
        val pending = goAsync()
        var isOver = false
        val finish = {
            if (!isOver) pending.finish()
            isOver = true
        }
        val shown = Shown(context)
        if (!text.isNullOrEmpty()) shown.answered(about, text)
        if (Notifications.hear(finish)) {
            // Android gives it ten seconds.
            Handler(Looper.getMainLooper()).postDelayed(finish, 8_000)
            return
        }
        shown.remove { Shown.agree(about, it) }
        if (!text.isNullOrEmpty()) {
            val words = mapOf("title" to "Open Matty to send your reply", "body" to text)
            shown.show(words, about + mapOf("reply" to ""))
        }
        Handler(Looper.getMainLooper()).postDelayed(finish, 2 * Shown.ANSWERED)
    }
}

/** The notifications on the phone, one for each conversation. */
class Shown(private val context: Context) {
    private val manager = NotificationManagerCompat.from(context)

    /** Shows one, and with it those before it from the same conversation. */
    fun show(said: Map<String, Any?>, about: Map<String, String>) {
        fun word(key: String) = said[key] as? String ?: ""
        manager.createNotificationChannel(
            NotificationChannelCompat.Builder(MESSAGES, NotificationManagerCompat.IMPORTANCE_HIGH)
                .setName("Messages")
                .setDescription("New messages")
                .build()
        )
        val isMessage = !about["reply"].isNullOrEmpty()
        val place = listOf("account", "channel", "root").joinToString("/") { about[it].orEmpty() }
        val tag = if (isMessage) place else "$place/${about["post"]}/${word("title")}"
        val extras = Bundle().apply { putBundle(MATTY, bundle(about)) }
        val notification = NotificationCompat.Builder(context, MESSAGES)
            .setSmallIcon(R.drawable.notification)
            .setColor(context.getColor(R.color.mark_first))
            .setContentTitle(word("title"))
            .setContentText(word("body"))
            .setSubText(word("server").ifEmpty { null })
            .setCategory(NotificationCompat.CATEGORY_MESSAGE)
            .setPriority(NotificationCompat.PRIORITY_HIGH)
            .setDefaults(NotificationCompat.DEFAULT_ALL)
            .setSilent(said["sound"] == false)
            .setAutoCancel(true)
            .setContentIntent(open(about, tag))
            .addExtras(extras)
        if (isMessage) {
            val isDirect = word("author").isEmpty()
            val author = Person.Builder()
                .setName(word(if (isDirect) "title" else "author").removePrefix("@"))
                .build()
            notification
                .setStyle(
                    before(tag)
                        .setConversationTitle(if (isDirect) null else word("title"))
                        .setGroupConversation(!isDirect)
                        .addMessage(word("words"), System.currentTimeMillis(), author)
                )
                .addAction(reply(about, tag))
                .addAction(read(about, tag))
        } else {
            notification.setStyle(NotificationCompat.BigTextStyle().bigText(word("body")))
        }
        try {
            manager.notify(tag, 0, notification.build())
        } catch (_: SecurityException) {
            // The user does not let Matty notify them.
        }
    }

    /** The messages a conversation's notification has now. */
    private fun before(tag: String): MessagingStyle =
        system().activeNotifications.firstOrNull { it.tag == tag }
            ?.let { MessagingStyle.extractMessagingStyleFromNotification(it.notification) }
            ?: MessagingStyle(Person.Builder().setName("You").build())

    private fun open(about: Map<String, String>, tag: String): PendingIntent =
        PendingIntent.getActivity(
            context,
            tag.hashCode(),
            Intent(context, MainActivity::class.java)
                .setAction(Intent.ACTION_MAIN)
                .putExtra(MATTY, bundle(about))
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                .addFlags(Intent.FLAG_ACTIVITY_CLEAR_TOP or Intent.FLAG_ACTIVITY_SINGLE_TOP),
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )

    private fun reply(about: Map<String, String>, tag: String): NotificationCompat.Action {
        // Android writes the reply into it, which it can only until 12 on its own.
        val mutable =
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) PendingIntent.FLAG_MUTABLE else 0
        return NotificationCompat.Action.Builder(0, "Reply", tell(REPLY, about, tag, mutable))
            .addRemoteInput(RemoteInput.Builder(REPLY).setLabel("Reply").build())
            .setSemanticAction(NotificationCompat.Action.SEMANTIC_ACTION_REPLY)
            .setShowsUserInterface(false)
            .setAllowGeneratedReplies(true)
            .build()
    }

    private fun read(about: Map<String, String>, tag: String): NotificationCompat.Action =
        NotificationCompat.Action.Builder(
            0, "Mark as read", tell(READ, about, tag, PendingIntent.FLAG_IMMUTABLE)
        )
            .setSemanticAction(NotificationCompat.Action.SEMANTIC_ACTION_MARK_AS_READ)
            .setShowsUserInterface(false)
            .build()

    private fun tell(
        what: String, about: Map<String, String>, tag: String, flag: Int
    ): PendingIntent = PendingIntent.getBroadcast(
        context,
        tag.hashCode(),
        Intent(context, NotificationAnswers::class.java)
            .setAction(what)
            .putExtra(MATTY, bundle(about)),
        PendingIntent.FLAG_UPDATE_CURRENT or flag,
    )

    /**
     * Shows the user's answer in the notification it was written in, and takes
     * that away a moment later. Android keeps one that goes at once, for good.
     */
    fun answered(about: Map<String, String>, text: String) {
        for (active in system().activeNotifications) {
            val its = active.notification.extras.getBundle(MATTY) ?: continue
            val style =
                MessagingStyle.extractMessagingStyleFromNotification(active.notification)
            if (style == null || !agree(about, words(its))) continue
            style.addMessage(text, System.currentTimeMillis(), null as Person?)
            val again = NotificationCompat.Builder(context, active.notification)
                .setStyle(style)
                .setSilent(true)
                .build()
            try {
                manager.notify(active.tag, active.id, again)
            } catch (_: SecurityException) {
                continue
            }
            leaving += active.tag
            Handler(Looper.getMainLooper()).postDelayed({
                leaving -= active.tag
                // Unless someone wrote meanwhile.
                val count = before(active.tag).messages.size
                if (count == style.messages.size) manager.cancel(active.tag, active.id)
            }, ANSWERED)
        }
    }

    /** Takes off the phone those that [isOver] picks. */
    fun remove(isOver: (Map<String, String>) -> Boolean) {
        for (active in system().activeNotifications) {
            if (active.tag in leaving) continue
            val about = active.notification.extras.getBundle(MATTY) ?: continue
            if (isOver(words(about))) manager.cancel(active.tag, active.id)
        }
    }

    private fun system() = context.getSystemService(NotificationManager::class.java)

    companion object {
        /** What a notification is about. */
        val KEYS = listOf("account", "channel", "root", "post", "reply")
        const val REPLY = "dev.karyalabs.matty.REPLY"
        const val ANSWERED = 1_500L
        private const val READ = "dev.karyalabs.matty.READ"
        private const val MATTY = "matty"
        private const val MESSAGES = "messages"

        /** Those that [answered] takes away. */
        private val leaving = Collections.synchronizedSet(mutableSetOf<String>())

        private fun bundle(about: Map<String, String>) =
            Bundle().apply { about.forEach { (key, word) -> putString(key, word) } }

        private fun words(about: Bundle) = KEYS.associateWith { about.getString(it).orEmpty() }

        /** Null when it is no notification's. Any app can have made the intent. */
        fun about(intent: Intent): Map<String, String>? = try {
            intent.getBundleExtra(MATTY)?.let(::words)
        } catch (_: RuntimeException) {
            null
        }

        /** Whether a notification is from this channel, or this thread in it. */
        fun agree(place: Map<String, String>, about: Map<String, String>): Boolean =
            !place["account"].isNullOrEmpty() && listOf("account", "channel", "root")
                .all { place[it].orEmpty() == about[it].orEmpty() }
    }
}
