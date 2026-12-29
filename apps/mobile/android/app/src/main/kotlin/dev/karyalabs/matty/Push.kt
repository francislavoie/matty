package dev.karyalabs.matty

import android.content.Context
import android.util.Base64
import com.google.android.gms.tasks.Task
import com.google.android.gms.tasks.Tasks
import com.google.firebase.FirebaseApp
import com.google.firebase.messaging.FirebaseMessaging
import com.google.firebase.messaging.FirebaseMessagingService
import com.google.firebase.messaging.RemoteMessage
import java.security.GeneralSecurityException
import java.security.SecureRandom
import javax.crypto.Cipher
import javax.crypto.spec.GCMParameterSpec
import javax.crypto.spec.SecretKeySpec
import org.json.JSONException
import org.json.JSONObject

/** Hears from Google, also when the app is not running. */
class PushService : FirebaseMessagingService() {
    override fun onMessageReceived(message: RemoteMessage) {
        message.data["m"]?.let(Push(this)::take)
    }

    @Deprecated("Firebase's newer way does not give the token that servers are told.")
    override fun onNewToken(token: String) = Notifications.renewed(token)
}

/**
 * What servers send while the app is closed (docs/notifications.md). They
 * encrypt it with the account's key, which only they and this phone have, so
 * neither Karya Labs nor Google can read what they pass on.
 */
class Push(private val context: Context) {
    /** The accounts' keys in base64. They have to be here without Flutter. */
    private val keys = context.getSharedPreferences("push", Context.MODE_PRIVATE)

    /** Null when the app was built without Firebase (push.properties). */
    private val messaging
        get() = FirebaseApp.getApps(context).firstOrNull()?.let { FirebaseMessaging.getInstance() }

    val isSetUp get() = messaging != null

    /** What Google calls the app on this phone, or null when it does not say. */
    fun token(told: (String?) -> Unit) {
        val messaging = messaging ?: return told(null)
        // One that is about to go would still be the answer.
        @Suppress("DEPRECATION")
        forgetting.continueWithTask { messaging.token }
            .addOnCompleteListener { told(if (it.isSuccessful) it.result else null) }
    }

    /** Nothing arrives any more, until [token] is asked for again. */
    fun forget() {
        @Suppress("DEPRECATION")
        messaging?.let { forgetting = it.deleteToken() }
    }

    /** The key of an account, which is made the first time. */
    fun key(account: String): String = keys.getString(account, null) ?: run {
        val made = ByteArray(32).also(SecureRandom()::nextBytes)
        Base64.encodeToString(made, Base64.NO_WRAP)
            .also { keys.edit().putString(account, it).commit() }
    }

    /** Forgets the keys of every other account. */
    fun keep(accounts: List<*>) {
        val gone = keys.all.keys.filter { it !in accounts }
        if (gone.isEmpty()) return
        keys.edit().apply { gone.forEach(::remove) }.commit()
    }

    /** Does what a server's message says, if it is for an account that is here. */
    fun take(message: String) {
        val sealed = try {
            Base64.decode(message, Base64.DEFAULT)
        } catch (_: IllegalArgumentException) {
            return
        }
        val (account, said) = keys.all.firstNotNullOfOrNull { (account, key) ->
            open(sealed, key as String)?.let { account to it }
        } ?: return
        fun word(key: String) = said.opt(key) as? String ?: ""
        // The account whose key it is, so that no server speaks for another's.
        val about = Shown.KEYS.associateWith(::word) + ("account" to account)
        when (word("type")) {
            "message" -> {
                if (Notifications.isShowing(about)) return
                val words = mapOf(
                    "title" to word("title").ifEmpty { "Matty" },
                    "body" to word("body"),
                    "words" to word("body"),
                    "sound" to said.opt("sound"),
                )
                Shown(context).show(words, about)
            }
            "clear" -> Shown(context).remove { Shown.agree(about, it) }
        }
    }

    /** Null when it is not for this key. The nonce comes before the rest. */
    private fun open(sealed: ByteArray, key: String): JSONObject? {
        if (sealed.size < NONCE) return null
        return try {
            val secret = SecretKeySpec(Base64.decode(key, Base64.DEFAULT), "AES")
            val cipher = Cipher.getInstance("AES/GCM/NoPadding")
            cipher.init(Cipher.DECRYPT_MODE, secret, GCMParameterSpec(128, sealed, 0, NONCE))
            JSONObject(String(cipher.doFinal(sealed, NONCE, sealed.size - NONCE)))
        } catch (_: GeneralSecurityException) {
            null
        } catch (_: JSONException) {
            null
        }
    }

    private companion object {
        const val NONCE = 12

        /** Until Google has forgotten the last token. */
        var forgetting: Task<Void> = Tasks.forResult(null)
    }
}
