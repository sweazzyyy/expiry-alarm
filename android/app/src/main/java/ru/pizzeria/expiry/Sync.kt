package ru.pizzeria.expiry

import android.app.AlarmManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.net.ConnectivityManager
import android.net.NetworkCapabilities
import android.os.Build
import android.provider.Settings
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull

/** Обмен списком с главным компьютером. Сам обмен и слияние написаны на Rust: src/sync.rs. */
object Sync {
    private const val PERIOD = 3_000L
    private const val REST = 15 * 60_000L
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main)
    private var watching: Job? = null

    fun on(): Boolean = Core.ask("view").getJSONObject("sync").getBoolean("on")

    /** Один обмен. Возвращает текст ошибки или null. */
    suspend fun run(c: Context, code: String? = null): String? {
        if (code == null && !on()) return null
        val app = c.applicationContext
        return try {
            val r = withContext(Dispatchers.IO) {
                useWifi(app)
                Core.ask("sync", "device" to name(app), "code" to (code ?: ""))
            }
            if (r.getBoolean("changed")) Alarms.refresh(app) else App.changed()
            if (code != null) background(app)
            null
        } catch (e: CoreError) {
            App.changed()
            e.message
        }
    }

    /** После изменения на телефоне: отправить сразу, не дожидаясь очереди. */
    fun soon(c: Context) = scope.launch { run(c) }.let {}

    /** Перед звонком узнаём, не списали ли продукт на другом устройстве. Компьютер может не ответить, поэтому ждём недолго. */
    suspend fun beforeRinging(c: Context) {
        if (!on()) return
        val job = scope.launch { run(c) }
        withTimeoutOrNull(PERIOD) { job.join() }
    }

    /** Частый обмен, пока программа на экране. */
    fun watch(c: Context) {
        watching?.cancel()
        watching = scope.launch { while (true) { run(c); delay(PERIOD) } }
    }
    fun unwatch() { watching?.cancel() }

    fun off(c: Context) {
        Core.ask("sync_off")
        background(c)
        App.changed()
    }

    /** Редкий обмен, пока программа свёрнута. */
    fun background(c: Context) {
        val manager = c.getSystemService(AlarmManager::class.java)
        val p = PendingIntent.getBroadcast(c, 3, Intent(c, SyncReceiver::class.java), PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE)
        if (on()) manager.setAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, System.currentTimeMillis() + REST, p) else manager.cancel(p)
    }

    /** Если у Wi-Fi нет интернета, телефон отправляет всё через мобильную сеть, а компьютера там нет. */
    private fun useWifi(c: Context) {
        val manager = c.getSystemService(ConnectivityManager::class.java)
        @Suppress("DEPRECATION")
        val local = manager.allNetworks.find {
            val n = manager.getNetworkCapabilities(it) ?: return@find false
            !n.hasTransport(NetworkCapabilities.TRANSPORT_VPN) &&
                (n.hasTransport(NetworkCapabilities.TRANSPORT_WIFI) || n.hasTransport(NetworkCapabilities.TRANSPORT_ETHERNET))
        }
        manager.bindProcessToNetwork(local)
    }

    private fun name(c: Context): String = Settings.Global.getString(c.contentResolver, Settings.Global.DEVICE_NAME)?.ifBlank { null } ?: Build.MODEL

    class SyncReceiver : BroadcastReceiver() {
        override fun onReceive(c: Context, i: Intent) {
            background(c)
            val pending = goAsync()
            scope.launch {
                try { withTimeoutOrNull(9_000) { scope.launch { run(c) }.join() } } finally { pending.finish() }
            }
        }
    }
}
