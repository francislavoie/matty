package dev.karyalabs.matty

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent

/**
 * Does what [PushService] does, for scripts/android-walk, where there is no
 * Google to send anything: `account` and `key` give an account its key, and `m`
 * is a server's message. Only debug builds have it.
 */
class PushTry : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        val account = intent.getStringExtra("account")
        if (account != null) {
            context.getSharedPreferences("push", Context.MODE_PRIVATE).edit()
                .putString(account, intent.getStringExtra("key")).commit()
        }
        intent.getStringExtra("m")?.let(Push(context)::take)
    }
}
