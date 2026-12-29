package com.sgbuscommute

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent

/** Re-arm commute alarms after a reboot (they don't survive it) or an app update. */
class BootReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        if (intent.action == Intent.ACTION_BOOT_COMPLETED ||
            intent.action == Intent.ACTION_MY_PACKAGE_REPLACED
        ) {
            AlarmScheduler.arm(context)
        }
    }
}
