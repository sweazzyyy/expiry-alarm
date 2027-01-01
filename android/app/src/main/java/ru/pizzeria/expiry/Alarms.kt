package ru.pizzeria.expiry

import android.app.AlarmManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import androidx.core.content.ContextCompat

object Alarms {
    private const val FLAGS = PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE

    fun open(c: Context): PendingIntent =
        PendingIntent.getActivity(c, 0, Intent(c, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP), FLAGS)

    /** Ставит системный будильник на ближайшее событие. Он срабатывает и в режиме сна. */
    fun schedule(c: Context) {
        val manager = c.getSystemService(AlarmManager::class.java)
        val ring = PendingIntent.getBroadcast(c, 1, Intent(c, AlarmReceiver::class.java), FLAGS)
        val next = Core.ask("next")
        if (next.isNull("at")) {
            manager.cancel(ring)
            return
        }
        val at = next.getLong("at")
        try {
            manager.setAlarmClock(AlarmManager.AlarmClockInfo(at, open(c)), ring)
        } catch (_: SecurityException) {
            // В Android 12 точные будильники можно запретить: тогда сработает с задержкой в несколько минут.
            manager.setAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, at, ring)
        }
    }

    /** После любого изменения списка: переставить будильник и поправить звонок. */
    fun refresh(c: Context) {
        schedule(c)
        RingService.poke(c)
        App.changed()
    }
}

class AlarmReceiver : BroadcastReceiver() {
    override fun onReceive(c: Context, i: Intent) =
        ContextCompat.startForegroundService(c, Intent(c, RingService::class.java)).let {}
}

/** Перезагрузка, обновление программы и смена времени сбрасывают системные будильники. */
class RestoreReceiver : BroadcastReceiver() {
    override fun onReceive(c: Context, i: Intent) {
        Alarms.schedule(c)
        Sync.background(c)
    }
}
