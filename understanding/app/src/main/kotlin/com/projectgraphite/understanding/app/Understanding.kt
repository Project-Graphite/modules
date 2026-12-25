package com.projectgraphite.understanding.app

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import java.util.concurrent.Executors

const val PORT = 47890
private const val CHANNEL = "running"

class Understanding : Service() {
    private val starter = Executors.newSingleThreadExecutor()
    private var mind: Mind? = null
    private var door: Door? = null

    override fun onCreate() {
        super.onCreate()
        getSystemService(NotificationManager::class.java)
            .createNotificationChannel(NotificationChannel(CHANNEL, getString(R.string.running), NotificationManager.IMPORTANCE_MIN))
        startForeground(
            1,
            Notification.Builder(this, CHANNEL)
                .setSmallIcon(R.drawable.mark)
                .setContentTitle(getString(R.string.running))
                .setContentIntent(PendingIntent.getActivity(this, 0, Intent(this, MainActivity::class.java), PendingIntent.FLAG_IMMUTABLE))
                .build(),
        )
    }

    override fun onStartCommand(intent: Intent?, flags: Int, id: Int): Int {
        starter.execute {
            val mind = mind ?: Mind(applicationContext, packageManager.getPackageInfo(packageName, 0).longVersionCode).also { mind = it }
            val key = Settings(this).key.takeIf { Settings(this).open }
            if (door != null && intent?.action != REOPEN) return@execute
            door?.close()
            door = Door(PORT, key, Answers(mind)::answer)
        }
        return START_STICKY
    }

    override fun onDestroy() {
        starter.execute {
            door?.close()
            mind?.close()
        }
        starter.shutdown()
        super.onDestroy()
    }

    override fun onBind(intent: Intent?) = null

    companion object {
        const val REOPEN = "com.projectgraphite.understanding.REOPEN"

        fun start(context: Context, action: String? = null) {
            context.startForegroundService(Intent(context, Understanding::class.java).setAction(action))
        }
    }
}

class Boot : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) = Understanding.start(context)
}
