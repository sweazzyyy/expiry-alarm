package ru.pizzeria.expiry

import android.app.Notification
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.os.PowerManager
import androidx.core.app.NotificationCompat
import androidx.core.app.ServiceCompat
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeoutOrNull
import org.json.JSONObject

/** Звонит, пока есть просроченные продукты: повторяет сигнал и голос, держит уведомление. */
class RingService : Service() {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main)
    private val wake = Channel<Unit>(Channel.CONFLATED)
    private lateinit var sound: Sound
    private lateinit var lock: PowerManager.WakeLock
    private var job: Job? = null

    override fun onBind(i: Intent?) = null

    override fun onCreate() {
        super.onCreate()
        running = this
        sound = Sound(this)
        lock = getSystemService(PowerManager::class.java).newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "expiry:ring")
        lock.acquire()
    }

    override fun onStartCommand(i: Intent?, flags: Int, id: Int): Int {
        if (i?.action == MUTE) {
            App.mute(this, 5)
            sound.stop()
        }
        if (job?.isActive == true) {
            wake.trySend(Unit)
        } else {
            // Система ждёт уведомление сразу после запуска, точный текст поставит первый же проход.
            show(App.SOON, "Будильник сроков", "Проверяем сроки", false)
            job = scope.launch { loop() }
        }
        return START_NOT_STICKY
    }

    private suspend fun loop() {
        var last = 0L
        var kept = false
        Sync.beforeRinging(this)
        // Если продукт спишут на другом устройстве, звонок здесь тоже должен смолкнуть.
        val watch = scope.launch { while (true) { delay(3_000); Sync.run(this@RingService) } }
        while (true) {
            val t = Core.ask("tick")
            Alarms.schedule(this)
            App.changed()
            val settings = t.getJSONObject("settings")
            val muted = System.currentTimeMillis() < App.mutedUntil(this)
            val speak = settings.getBoolean("speak")
            val chime = settings.getBoolean("soundOn")
            fun ring(kind: String, text: String) {
                if (!muted) sound.play(settings, kind.takeIf { speak }, text.takeIf { speak }, chime)
            }
            val soon = t.optJSONObject("soon")
            val expired = t.optJSONObject("expired")
            if (expired == null) {
                if (soon != null) {
                    show(App.SOON, soon.getString("title"), soon.getString("body"), false)
                    kept = true
                    ring("soon", soon.getString("text"))
                    // Даём договорить и только потом завершаем службу.
                    withTimeoutOrNull(25_000) { wake.receive() } ?: break
                    continue
                }
                break
            }
            kept = false
            val fresh = t.optJSONObject("fresh")
            show(App.EXPIRED, expired.getString("title"), expired.getString("body"), true, alert = fresh != null)
            if (soon != null) notify(SOON_ID, build(App.SOON, soon.getString("title"), soon.getString("body"), false))
            val now = System.currentTimeMillis()
            val repeat = settings.getLong("repeatSec") * 1000
            when {
                fresh != null || now - last >= repeat -> {
                    last = now
                    ring("expired", (fresh ?: expired).getString("text"))
                }
                soon != null -> ring("soon", soon.getString("text"))
            }
            withTimeoutOrNull((last + repeat - System.currentTimeMillis()).coerceAtLeast(500)) { wake.receive() }
        }
        watch.cancel()
        ServiceCompat.stopForeground(this, if (kept) ServiceCompat.STOP_FOREGROUND_DETACH else ServiceCompat.STOP_FOREGROUND_REMOVE)
        stopSelf()
    }

    private fun build(channel: String, title: String, body: String, mute: Boolean, alert: Boolean = true): Notification {
        val b = NotificationCompat.Builder(this, channel)
            .setSmallIcon(R.drawable.ic_bell)
            .setColor(getColor(R.color.accent))
            .setContentTitle(title)
            .setContentText(body)
            .setStyle(NotificationCompat.BigTextStyle().bigText(body))
            .setContentIntent(Alarms.open(this))
            .setCategory(NotificationCompat.CATEGORY_ALARM)
            .setPriority(NotificationCompat.PRIORITY_HIGH)
            .setOnlyAlertOnce(!alert)
            .setAutoCancel(!mute)
        if (mute) {
            val i = Intent(this, RingService::class.java).setAction(MUTE)
            val p = PendingIntent.getForegroundService(this, 2, i, PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE)
            b.setOngoing(true).addAction(0, "Списать", Alarms.open(this)).addAction(0, "Тишина 5 мин", p)
        }
        return b.build()
    }

    private fun show(channel: String, title: String, body: String, mute: Boolean, alert: Boolean = true) {
        // У каждого вида свой номер: сменить канал у показанного уведомления нельзя.
        val id = if (channel == App.EXPIRED) EXPIRED_ID else SOON_ID
        val n = build(channel, title, body, mute, alert)
        ServiceCompat.startForeground(this, id, n, ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PLAYBACK)
        if (id == EXPIRED_ID) getSystemService(NotificationManager::class.java).cancel(SOON_ID)
    }

    private fun notify(id: Int, n: Notification) = getSystemService(NotificationManager::class.java).notify(id, n)

    override fun onDestroy() {
        running = null
        scope.cancel()
        sound.release()
        if (lock.isHeld) lock.release()
        super.onDestroy()
    }

    companion object {
        private const val MUTE = "mute"
        const val EXPIRED_ID = 10
        const val SOON_ID = 11
        private var running: RingService? = null

        /** Списание или тишина: уже идущий звонок сразу это учитывает. */
        fun poke(c: Context) {
            val s = running ?: return
            if (Core.ask("view").getInt("expiredTotal") == 0 || System.currentTimeMillis() < App.mutedUntil(c)) s.sound.stop()
            s.wake.trySend(Unit)
        }
    }
}
