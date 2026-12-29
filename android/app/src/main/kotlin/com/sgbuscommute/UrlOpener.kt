package com.sgbuscommute

import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.util.Log

/** Opens a web page in the user's browser. Called from Rust over JNI. */
object UrlOpener {
    @JvmStatic
    fun open(context: Context, url: String) {
        val intent = Intent(Intent.ACTION_VIEW, Uri.parse(url))
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        try {
            context.startActivity(intent)
        } catch (e: ActivityNotFoundException) {
            Log.w("sgbr", "UrlOpener: no browser installed", e)
        }
    }
}
