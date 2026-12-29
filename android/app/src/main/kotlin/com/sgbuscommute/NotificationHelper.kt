package com.sgbuscommute

import android.app.NotificationChannel
import android.app.NotificationManager
import android.content.Context

/** The commute notification's channel and id. */
object NotificationHelper {
    const val CHANNEL_ID = "sgbr_commute"
    const val NOTIF_ID = 1

    fun ensureChannel(context: Context) {
        val nm = context.getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager
        nm.createNotificationChannel(
            NotificationChannel(
                CHANNEL_ID,
                "Commute arrivals",
                NotificationManager.IMPORTANCE_DEFAULT,
            )
        )
    }
}
