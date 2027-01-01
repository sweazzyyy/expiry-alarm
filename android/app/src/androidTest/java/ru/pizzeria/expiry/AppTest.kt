package ru.pizzeria.expiry

import android.app.Activity
import android.app.Instrumentation
import android.app.NotificationManager
import android.content.Intent
import android.content.IntentFilter
import android.graphics.Bitmap
import android.media.AudioAttributes
import android.media.AudioManager
import android.net.Uri
import android.speech.RecognizerIntent
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import androidx.test.uiautomator.By
import androidx.test.uiautomator.UiDevice
import androidx.test.uiautomator.Until
import java.io.File
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith

@RunWith(AndroidJUnit4::class)
class AppTest {
    private val tools = InstrumentationRegistry.getInstrumentation()
    private val c = tools.targetContext
    private val device = UiDevice.getInstance(tools)
    private val now get() = System.currentTimeMillis()

    private fun shot(name: String) {
        Thread.sleep(1200)
        val b = tools.uiAutomation.takeScreenshot() ?: return
        val f = File(c.filesDir, "shots/$name.jpg").apply { parentFile?.mkdirs() }
        f.outputStream().use { Bitmap.createScaledBitmap(b, 400, 400 * b.height / b.width, true).compress(Bitmap.CompressFormat.JPEG, 72, it) }
    }
    /** Сразу после кнопки «Домой» система не даёт программе открывать окна, поэтому запускаем из оболочки или повторяем. */
    private fun launch(i: Intent? = null) {
        repeat(4) {
            if (i == null) device.executeShellCommand("am start -W -f 0x10008000 -n ${c.packageName}/.MainActivity")
            else c.startActivity(i.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TASK))
            if (device.wait(Until.hasObject(By.pkg(c.packageName).depth(0)), 6_000)) {
                Thread.sleep(1500)
                return
            }
        }
        shot("0-not-opened")
        val focus = device.executeShellCommand("dumpsys window").lines().filter { "mCurrentFocus" in it || "mFocusedApp" in it }
        val main = android.os.Looper.getMainLooper().thread.stackTrace.take(25).joinToString("\n  ")
        throw AssertionError("программа не открылась, на экране: $focus\nокна: ${tools.uiAutomation.windows.map { it.title }}\nглавный поток:\n  $main")
    }
    private fun tap(text: String) {
        val o = device.wait(Until.findObject(By.text(text)), 10_000)
        assertNotNull("нет кнопки «$text»", o)
        o.click()
        Thread.sleep(700)
    }
    private fun labels(): Uri {
        val f = File(c.cacheDir, "shared/labels.png").apply { parentFile?.mkdirs() }
        tools.context.assets.open("labels.png").use { a -> f.outputStream().use { a.copyTo(it) } }
        return androidx.core.content.FileProvider.getUriForFile(c, "${c.packageName}.files", f)
    }

    @Before
    fun clean() {
        if (android.os.Build.VERSION.SDK_INT >= 33) device.executeShellCommand("pm grant ${c.packageName} android.permission.POST_NOTIFICATIONS")
        Core.ask("reset")
        App.mute(c, 0)
        Alarms.refresh(c)
    }

    @Test
    fun screens() {
        Core.ask("add", "name" to "Сыр моцарелла", "location" to "Холодильник 1", "comment" to "открытая упаковка", "at" to now - 3 * 60_000)
        Core.ask("add", "name" to "Тесто", "location" to "Пекарский стол", "at" to now + 12 * 60_000)
        Core.ask("add", "name" to "Соус томатный с длинным названием для проверки переноса", "location" to "Саладетта", "at" to now + 30 * 3_600_000)
        launch()
        shot("1-list")
        device.findObject(By.desc("Поделиться")).click()
        Thread.sleep(700)
        shot("1-share")
        tap("Файлом")
        Thread.sleep(2500)
        shot("1-share-sheet")
        val file = File(c.cacheDir, "shared").listFiles()!!.filter { it.name.startsWith("sroki-") }.maxBy { it.lastModified() }
        assertEquals("Эти будильники уже есть в списке", Core.ask("import", "path" to file.path).getString("text"))
        launch()
        tap("Списать")
        shot("2-writeoff")
        tap("1 кг")
        // Такая же кнопка есть в уведомлении сверху, нужна нижняя, из окна.
        device.findObjects(By.text("Списать")).maxBy { it.visibleCenter.y }.click()
        Thread.sleep(1000)
        assertEquals(0, Core.ask("view").getInt("expiredTotal"))
        tap("Отчёты")
        shot("3-reports")
        tap("Настройки")
        shot("4-settings")
        device.swipe(500, 1900, 500, 500, 20)
        shot("4-settings-b")
        tap("Будильники")
        tap("Создать")
        shot("5-create")
        device.pressBack()
        assertTrue(device.wait(Until.hasObject(By.text("Тесто")), 5_000))
    }

    @Test
    fun photo() {
        val r = runBlocking { Ocr.read(c, labels()) }!!
        val d = Core.ask("photo", "lines" to r.lines).list("drafts")
        assertEquals(r.text, 2, d.size)
        assertEquals("Сыр моцарелла|25.12.2026 02:19|Холодильник 1", d[0].run { "${getString("name")}|${getString("date")} ${getString("time")}|${getString("location")}" })
        assertEquals("Соус грибной|24.12.2026 20:19|Саладетта", d[1].run { "${getString("name")}|${getString("date")} ${getString("time")}|${getString("location")}" })
        launch(Intent(c, MainActivity::class.java).setAction(Intent.ACTION_SEND).setType("image/png").putExtra(Intent.EXTRA_STREAM, labels()))
        assertTrue(device.wait(Until.hasObject(By.textStartsWith("Сверьте с фото")), 60_000))
        shot("6-photo")
    }

    /** Распознаватель подменён готовым ответом, остальной путь настоящий. */
    @Test
    fun voice() {
        val said = arrayListOf("тест завтра в 14:00", "тесто пекарский стол завтра в 14:00 потом сыр моцареллу в холодильнике один через двое суток")
        val answer = Instrumentation.ActivityResult(Activity.RESULT_OK, Intent().putStringArrayListExtra(RecognizerIntent.EXTRA_RESULTS, said))
        val monitor = tools.addMonitor(IntentFilter(RecognizerIntent.ACTION_RECOGNIZE_SPEECH), answer, true)
        launch()
        shot("9-mic")
        device.findObject(By.desc("Создать голосом")).click()
        assertTrue(device.wait(Until.hasObject(By.text("Создать: 2")), 10_000))
        assertEquals(1, monitor.hits)
        shot("9-voice")
        tap("Создать: 2")
        Thread.sleep(1000)
        val names = Core.ask("view").list("days").flatMap { it.list("rows") }.map { "${it.getString("name")}|${it.getString("meta")}" }
        assertEquals(listOf("Тесто|Пекарский стол", "Сыр моцарелла|Холодильник 1"), names)
        tap("Создать")
        shot("9-create")
        tools.removeMonitor(monitor)
    }

    /** Главный компьютер изображает процесс на самом сервере сборки: host_for_emulator в android/rust. */
    @Test
    fun sharedList() {
        fun names() = Core.ask("view").run { list("expired") + list("days").flatMap { it.list("rows") } }.map { it.getString("name") }
        fun until(seconds: Int, ready: () -> Boolean): Boolean {
            val end = now + seconds * 1000
            while (!ready() && now < end) Thread.sleep(250)
            return ready()
        }
        val code = "EXPIRY1|ci|${"07".repeat(32)}|47315|10.0.2.2"
        launch()
        tap("Настройки")
        shot("10-sync-off")
        device.findObjects(By.clazz("android.widget.EditText")).first().text = code
        tap("Подключить")
        assertTrue("нет связи с компьютером", device.wait(Until.hasObject(By.text("Подключено к главному компьютеру")), 15_000))
        shot("10-sync-on")
        assertTrue("${names()}", "Бекон" in names())

        // Звонит на свёрнутом телефоне, списывают на компьютере: телефон должен замолчать сам.
        device.pressHome()
        Thread.sleep(1500)
        Core.ask("add", "name" to "Звонок", "location" to "Витрина", "at" to now + 2_000)
        tools.runOnMainSync { Alarms.refresh(c) }
        val manager = c.getSystemService(NotificationManager::class.java)
        fun rings() = manager.activeNotifications.any { it.id == RingService.EXPIRED_ID }
        assertTrue("не зазвонил", until(20) { rings() })
        assertTrue("не замолчал после списания на компьютере", until(25) { !rings() })
        val report = Core.ask("report", "offset" to 0).list("rows").first { it.getString("name") == "Звонок" }
        assertEquals("Списано: 1 кг", report.getString("amount"))

        // Чужой код не подходит, а отключение оставляет данные на месте.
        tools.runOnMainSync { Sync.off(c) }
        assertTrue(runBlocking { Sync.run(c, code.replace("07", "08")) }!!.contains("больше не действует"))
        assertTrue("Бекон" in names())
    }

    /** Программа свёрнута, срок наступает: должны появиться уведомление и звонок. */
    @Test
    fun alarmRingsInBackground() {
        launch()
        Core.ask("add", "name" to "Ветчина", "location" to "Склад", "at" to now + 20_000)
        Alarms.refresh(c)
        device.pressHome()
        // Экран погас, система в глубоком сне: обычные таймеры в нём не срабатывают.
        device.sleep()
        device.executeShellCommand("dumpsys battery unplug")
        val doze = device.executeShellCommand("dumpsys deviceidle force-idle")
        assertTrue(doze, doze.contains("idle", true))
        val manager = c.getSystemService(NotificationManager::class.java)
        fun expired() = manager.activeNotifications.find { it.id == RingService.EXPIRED_ID }
        val end = now + 60_000
        while (expired() == null && now < end) Thread.sleep(500)
        assertEquals("Истёк срок: Ветчина", expired()?.notification?.extras?.getString("android.title"))
        val audio = c.getSystemService(AudioManager::class.java)
        fun ringing() = audio.activePlaybackConfigurations.any { it.audioAttributes.usage == AudioAttributes.USAGE_ALARM }
        val soon = now + 8_000
        while (!ringing() && now < soon) Thread.sleep(100)
        assertTrue("звук не играет", ringing())
        device.executeShellCommand("dumpsys deviceidle unforce")
        device.executeShellCommand("dumpsys battery reset")
        device.wakeUp()
        shot("7-lockscreen")
        device.executeShellCommand("wm dismiss-keyguard")
        Thread.sleep(1000)
        device.openNotification()
        Thread.sleep(2000)
        shot("8-notification")
        device.pressHome()
        val id = Core.ask("view").list("expired")[0].getString("id")
        Core.ask("write_off", "id" to id, "early" to false, "amount" to "Всё")
        tools.runOnMainSync { Alarms.refresh(c) }
        Thread.sleep(3000)
        assertEquals("уведомление должно исчезнуть после списания", null, expired())
    }
}
