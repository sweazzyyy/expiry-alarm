package ru.pizzeria.expiry

import android.app.Application
import android.app.NotificationChannel
import android.app.NotificationManager
import android.content.Context
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.update

class App : Application() {
    override fun onCreate() {
        super.onCreate()
        Core.ask("init", "dir" to filesDir.path, "private" to noBackupFilesDir.path)
        val manager = getSystemService(NotificationManager::class.java)
        // Звук играет сама программа: ей нужны сигнал, голос и повтор.
        for ((id, name) in listOf(EXPIRED to "Срок истёк", SOON to "Скоро истекает")) {
            manager.createNotificationChannel(NotificationChannel(id, name, NotificationManager.IMPORTANCE_HIGH).apply {
                setSound(null, null)
                enableVibration(true)
                lockscreenVisibility = android.app.Notification.VISIBILITY_PUBLIC
            })
        }
        Alarms.schedule(this)
        Sync.background(this)
    }

    companion object {
        const val EXPIRED = "expired"
        const val SOON = "soon"

        /** Растёт при каждом изменении данных, по нему обновляется экран. */
        val changes = MutableStateFlow(0)
        fun changed() = changes.update { it + 1 }

        private fun prefs(c: Context) = c.getSharedPreferences("app", Context.MODE_PRIVATE)
        fun mutedUntil(c: Context) = prefs(c).getLong("muted", 0)
        fun mute(c: Context, minutes: Int) {
            prefs(c).edit().putLong("muted", if (minutes == 0) 0 else System.currentTimeMillis() + minutes * 60_000L).apply()
            changed()
        }
    }
}
