package ru.pizzeria.expiry

import android.Manifest
import android.app.DatePickerDialog
import android.app.TimePickerDialog
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.provider.Settings
import android.speech.RecognizerIntent
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.PathEffect
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.window.Dialog
import androidx.core.app.NotificationManagerCompat
import androidx.core.content.ContextCompat
import androidx.core.content.FileProvider
import com.journeyapps.barcodescanner.ScanContract
import com.journeyapps.barcodescanner.ScanOptions
import java.io.File
import java.text.SimpleDateFormat
import java.util.Calendar
import java.util.Date
import java.util.Locale
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.json.JSONArray
import org.json.JSONObject

enum class Screen { List, Reports, Settings, Create, Photo, Voice }

/** Общие для экранов вещи: сообщения внизу и безопасный вызов логики. */
class Ui(val context: Context, private val say: (String) -> Unit) {
    fun toast(text: String) = say(text)

    /** Меняет данные, переставляет будильники и показывает ответ. */
    fun change(op: String, vararg args: Pair<String, Any?>): Boolean = try {
        val r = Core.ask(op, *args)
        Alarms.refresh(context)
        Sync.soon(context)
        if (r.has("text")) say(r.getString("text"))
        true
    } catch (e: CoreError) {
        say(e.message ?: "Не получилось")
        false
    }
}

@Composable
fun Root(shared: MutableState<Uri?>) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val snack = remember { SnackbarHostState() }
    val ui = remember { Ui(context) { scope.launch { snack.currentSnackbarData?.dismiss(); snack.showSnackbar(it) } } }
    var screen by remember { mutableStateOf(Screen.List) }
    var photos by remember { mutableStateOf<List<Uri>>(emptyList()) }
    val version by App.changes.collectAsState()
    var clock by remember { mutableIntStateOf(0) }
    LaunchedEffect(Unit) { while (true) { delay(15_000); clock++ } }
    var query by remember { mutableStateOf("") }
    val view = remember(version, clock, query) { Core.ask("view", "q" to query) }

    fun openPhotos(list: List<Uri>) {
        if (list.isNotEmpty()) { photos = list; screen = Screen.Photo }
    }
    LaunchedEffect(shared.value) { shared.value?.let { openPhotos(listOf(it)); shared.value = null } }
    BackHandler(screen != Screen.List) { screen = Screen.List }

    Scaffold(
        containerColor = P.bg,
        snackbarHost = { SnackbarHost(snack) { Snackbar(it, shape = RoundedCornerShape(12.dp), containerColor = P.raised, contentColor = P.text) } },
        bottomBar = {
            if (screen.ordinal <= Screen.Settings.ordinal) NavigationBar(containerColor = P.top) {
                val expired = view.getInt("expiredTotal")
                for ((s, icon, name) in listOf(
                    Triple(Screen.List, R.drawable.ic_bell, "Будильники"),
                    Triple(Screen.Reports, R.drawable.ic_clipboard_list, "Отчёты"),
                    Triple(Screen.Settings, R.drawable.ic_settings, "Настройки"),
                )) NavigationBarItem(
                    selected = screen == s,
                    onClick = { screen = s },
                    icon = {
                        BadgedBox({ if (s == Screen.List && expired > 0) Badge(containerColor = P.bad, contentColor = P.ink) { Text("$expired") } }) { Icon(androidx.compose.ui.res.painterResource(icon), null, Modifier.size(24.dp)) }
                    },
                    label = { Text(name, fontFamily = Sans, fontSize = 13.sp, maxLines = 1) },
                )
            }
        },
        floatingActionButton = {
            if (screen == Screen.List) Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                FloatingActionButton({ screen = Screen.Voice }, containerColor = P.paper, contentColor = P.ink, shape = RoundedCornerShape(14.dp)) {
                    Icon1(R.drawable.ic_mic, "Создать голосом", P.ink)
                }
                ExtendedFloatingActionButton(
                    onClick = { screen = Screen.Create }, containerColor = P.accent, contentColor = androidx.compose.ui.graphics.Color.White, shape = RoundedCornerShape(14.dp),
                ) {
                    Icon1(R.drawable.ic_plus, null, androidx.compose.ui.graphics.Color.White)
                    Spacer(Modifier.width(8.dp))
                    T("Создать", bold = true, color = androidx.compose.ui.graphics.Color.White)
                }
            }
        },
    ) { pad ->
        Box(Modifier.fillMaxSize().padding(pad).consumeWindowInsets(pad).imePadding()) {
            when (screen) {
                Screen.List -> ListScreen(ui, view, query, { query = it }) { screen = Screen.Settings }
                Screen.Reports -> ReportsScreen(ui, version)
                Screen.Settings -> SettingsScreen(ui, view)
                Screen.Create -> CreateScreen(ui, view, { screen = Screen.Voice }, ::openPhotos) { screen = Screen.List }
                Screen.Voice -> VoiceScreen(ui) { screen = Screen.List }
                Screen.Photo -> PhotoScreen(ui, photos, { screen = Screen.Create }) { screen = Screen.List }
            }
        }
    }
}

@Composable
private fun Title(text: String, back: (() -> Unit)? = null, actions: @Composable RowScope.() -> Unit = {}) = Row(
    Modifier.fillMaxWidth().heightIn(min = 56.dp), Arrangement.spacedBy(8.dp), Alignment.CenterVertically,
) {
    if (back != null) IconButton(back, Modifier.offset(x = (-12).dp)) { Icon1(R.drawable.ic_chevron_left, "Назад") }
    T(text, Modifier.weight(1f).offset(x = if (back != null) (-16).dp else 0.dp), size = 28.sp, bold = true, lines = 1)
    actions()
}

@Composable
private fun Page(content: @Composable ColumnScope.() -> Unit) =
    Column(Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(horizontal = 16.dp).padding(bottom = 24.dp), Arrangement.spacedBy(12.dp), content = content)

// ---------- список ----------

@Composable
private fun ListScreen(ui: Ui, view: JSONObject, query: String, search: (String) -> Unit, settings: () -> Unit) {
    var open by remember { mutableStateOf<JSONObject?>(null) }
    var sharing by remember { mutableStateOf(false) }
    val scope = rememberCoroutineScope()
    val muted = App.mutedUntil(ui.context) - System.currentTimeMillis()
    val expired = view.list("expired")
    LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(start = 16.dp, end = 16.dp, bottom = 96.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        item {
            Title("Будильники") {
                IconButton({ sharing = true }, enabled = view.getInt("active") > 0) { Icon1(R.drawable.ic_share_2, "Поделиться", if (view.getInt("active") > 0) P.text else P.edge) }
            }
        }
        item { Warnings(ui, view, settings) }
        if (view.getInt("active") > 5 || query.isNotEmpty()) item { Field(query, search, "Поиск") }
        if (muted > 0) item {
            Secondary("Включить звук, тишина ещё ${muted / 60_000 + 1} мин", Modifier.fillMaxWidth(), color = P.soon) { App.mute(ui.context, 0); RingService.poke(ui.context) }
        }
        if (expired.isNotEmpty()) {
            item { Caption("Пора списать") }
            items(expired, { it.getString("id") }) { a -> if (expired.size <= 2) BigLabel(a) { open = a } else AlarmRow(a) { open = a } }
            if (muted <= 0) item { Secondary("Тишина 5 мин", Modifier.fillMaxWidth()) { App.mute(ui.context, 5); RingService.poke(ui.context) } }
        }
        for (day in view.list("days")) {
            item { Caption(day.getString("title")) }
            items(day.list("rows"), { it.getString("id") }) { a -> AlarmRow(a) { open = a } }
        }
        if (view.getInt("active") == 0 || (expired.isEmpty() && view.list("days").isEmpty())) item {
            T(if (query.isEmpty()) "Активных будильников нет" else "Ничего не найдено", Modifier.fillMaxWidth().padding(top = 80.dp), color = P.second, align = TextAlign.Center)
        }
    }
    open?.let { WriteOff(ui, it) { open = null } }
    if (sharing) ShareDialog({ sharing = false }) { asFile ->
        sharing = false
        scope.launch {
            val f = File(ui.context.cacheDir, "shared/sroki-${date(System.currentTimeMillis(), "yyyy-MM-dd-HHmm")}.png").apply { parentFile?.mkdirs() }
            try {
                withContext(Dispatchers.IO) { Core.ask("picture", "path" to f.path) }
                share(ui.context, f, asFile)
            } catch (e: CoreError) { ui.toast("Не удалось сделать картинку") }
        }
    }
}

@Composable
private fun ShareDialog(close: () -> Unit, pick: (Boolean) -> Unit) = Dialog(close) {
    Column(Modifier.clip(RoundedCornerShape(18.dp)).background(P.panel).border(1.dp, P.line, RoundedCornerShape(18.dp)).padding(20.dp), Arrangement.spacedBy(8.dp)) {
        T("Поделиться списком", size = 21.sp, bold = true)
        Primary("Файлом", Modifier.fillMaxWidth().padding(top = 8.dp)) { pick(true) }
        T("Будильники можно загрузить на компьютере или другом телефоне", size = 14.sp, color = P.second)
        Secondary("Картинкой", Modifier.fillMaxWidth().padding(top = 8.dp)) { pick(false) }
        T("Только посмотреть: мессенджер сожмёт фото, и загрузить из него будильники не получится", size = 14.sp, color = P.second)
        Quiet("Отмена", Modifier.align(Alignment.End), onClick = close)
    }
}

/** Что мешает будильникам прозвучать. */
@Composable
private fun Warnings(ui: Ui, view: JSONObject, settings: () -> Unit) {
    val s = view.getJSONObject("settings")
    val allowed = NotificationManagerCompat.from(ui.context).areNotificationsEnabled()
    val (text, go) = when {
        !allowed -> "Уведомления запрещены, о сроках можно не узнать" to {
            ui.context.startActivity(Intent(Settings.ACTION_APP_NOTIFICATION_SETTINGS).putExtra(Settings.EXTRA_APP_PACKAGE, ui.context.packageName))
        }
        view.getJSONObject("sync").getBoolean("lost") -> "Нет связи с главным компьютером, список может быть устаревшим" to settings
        !s.getBoolean("speak") && !s.getBoolean("soundOn") -> "Звук и голос выключены, будильники сработают молча" to settings
        else -> return
    }
    Row(Modifier.fillMaxWidth().clip(RoundedCornerShape(12.dp)).background(P.raised).padding(start = 16.dp, end = 12.dp), verticalAlignment = Alignment.CenterVertically) {
        T(text, Modifier.weight(1f).padding(vertical = 12.dp), size = 15.sp, color = P.soon)
        Quiet("Настроить", onClick = go)
    }
}

/** Линия отрыва, как на бумажной наклейке. */
private fun Modifier.tear() = drawBehind {
    drawLine(P.paperLine, Offset(size.width, 0f), Offset(size.width, size.height), 1.dp.toPx(), pathEffect = PathEffect.dashPathEffect(floatArrayOf(4.dp.toPx(), 4.dp.toPx())))
}

@Composable
private fun BigLabel(a: JSONObject, open: () -> Unit) = Column(
    Modifier.fillMaxWidth().clip(RoundedCornerShape(8.dp)).background(P.paper).clickable(onClick = open).padding(16.dp), Arrangement.spacedBy(12.dp),
) {
    Row(Modifier.height(IntrinsicSize.Min), Arrangement.spacedBy(16.dp)) {
        Column(Modifier.fillMaxHeight().tear().padding(end = 16.dp), Arrangement.Center, Alignment.CenterHorizontally) {
            T(a.getString("time"), size = 46.sp, color = P.ink, label = true)
            T(a.getString("day"), size = 17.sp, color = P.ink2, label = true)
        }
        Column(Modifier.weight(1f), Arrangement.spacedBy(2.dp)) {
            T(a.getString("name"), size = 21.sp, color = P.ink, bold = true, lines = 2)
            if (a.getString("meta").isNotEmpty()) T(a.getString("meta"), size = 15.sp, color = P.ink2, lines = 2)
            T(a.getString("left"), size = 15.sp, color = P.inkRed, bold = true)
        }
    }
    Primary("Списать", Modifier.fillMaxWidth(), onClick = open)
}

@Composable
private fun AlarmRow(a: JSONObject, note: Pair<String, androidx.compose.ui.graphics.Color>? = null, right: String? = null, open: (() -> Unit)? = null) {
    val paper = a.getString("state") == "expired" && open != null
    val soon = a.getString("state") == "soon"
    val main = if (paper) P.ink else P.text
    val second = if (paper) P.ink2 else P.second
    Row(
        Modifier.fillMaxWidth().clip(RoundedCornerShape(if (paper) 8.dp else 12.dp)).background(if (paper) P.paper else P.panel)
            .then(if (open != null) Modifier.clickable(onClick = open) else Modifier).padding(12.dp).height(IntrinsicSize.Min),
        Arrangement.spacedBy(12.dp), Alignment.CenterVertically,
    ) {
        val tag = when {
            paper -> Modifier.fillMaxHeight().tear()
            soon -> Modifier.clip(RoundedCornerShape(4.dp)).background(P.raised).border(1.dp, P.soon, RoundedCornerShape(4.dp))
            else -> Modifier.clip(RoundedCornerShape(4.dp)).background(P.raised)
        }
        Column(Modifier.width(72.dp).then(tag).padding(vertical = 3.dp), Arrangement.Center, Alignment.CenterHorizontally) {
            T(a.getString("time"), size = 22.sp, color = if (soon) P.soon else main, label = true)
            T(a.getString("day"), size = 13.sp, color = if (soon) P.soon else second, label = true)
        }
        Column(Modifier.weight(1f)) {
            T(a.getString("name"), size = 17.sp, bold = true, color = main, lines = 2)
            if (note != null) T(note.first, size = 14.sp, color = if (paper) P.inkRed else note.second)
            else T(a.getString("left"), size = 14.sp, color = if (paper) P.inkRed else if (soon) P.soon else P.second)
            if (a.getString("meta").isNotEmpty()) T(a.getString("meta"), size = 14.sp, color = second, lines = 2)
            if (!right.isNullOrEmpty()) T(right, size = 14.sp, color = main, bold = true)
        }
    }
}

@Composable
private fun WriteOff(ui: Ui, a: JSONObject, close: () -> Unit) {
    var early by remember { mutableStateOf(a.getString("state") != "expired") }
    var amount by remember { mutableStateOf("") }
    var sure by remember { mutableStateOf(false) }
    Dialog(close) {
        Column(Modifier.clip(RoundedCornerShape(18.dp)).background(P.panel).border(1.dp, P.line, RoundedCornerShape(18.dp)).verticalScroll(rememberScrollState()).padding(20.dp), Arrangement.spacedBy(10.dp)) {
            T(a.getString("name"), size = 21.sp, bold = true)
            T(listOf(a.getString("meta"), "срок ${a.getString("expiry")}").filter { it.isNotEmpty() }.joinToString(" · "), size = 14.sp, color = P.second)
            if (sure) {
                T("Удалить этот будильник как ошибочный? Он не попадёт в отчёты")
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    Secondary("Отмена", Modifier.weight(1f)) { sure = false }
                    Secondary("Удалить", Modifier.weight(1f), color = P.bad) { ui.change("delete", "id" to a.getString("id")); close() }
                }
                return@Column
            }
            Choice("Истёк срок, списываю", !early, Modifier.fillMaxWidth()) { early = false }
            Choice("Закончилось раньше", early, Modifier.fillMaxWidth()) { early = true }
            Caption("Сколько списано")
            Chips(listOf("Всё", "Половина", "0,5 кг", "1 кг", "Ничего"), { it == amount }) { amount = it }
            Field(amount, { amount = it }, "Или своё, например 300 г")
            Primary(if (early) "Закрыть будильник" else "Списать", Modifier.fillMaxWidth()) {
                if (ui.change("write_off", "id" to a.getString("id"), "early" to early, "amount" to amount)) ui.toast(if (early) "Отмечено" else "Списано")
                close()
            }
            Row(Modifier.fillMaxWidth(), Arrangement.SpaceBetween) {
                Quiet("Удалить как ошибочный", color = P.bad) { sure = true }
                Quiet("Отмена", onClick = close)
            }
        }
    }
}

/** Тип image мессенджеры отправляют как фото и сжимают, теряя данные. Файл с общим типом уходит без изменений. */
private fun share(c: Context, f: File, asFile: Boolean) {
    val uri = FileProvider.getUriForFile(c, "${c.packageName}.files", f)
    val i = Intent(Intent.ACTION_SEND).setType(if (asFile) "application/octet-stream" else "image/png").putExtra(Intent.EXTRA_STREAM, uri).addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
    i.clipData = android.content.ClipData.newRawUri(null, uri)
    c.startActivity(Intent.createChooser(i, "Список сроков"))
}

// ---------- создание ----------

private fun date(ms: Long, format: String): String = SimpleDateFormat(format, Locale.forLanguageTag("ru")).format(Date(ms))

@Composable
private fun CreateScreen(ui: Ui, view: JSONObject, voice: () -> Unit, photos: (List<Uri>) -> Unit, done: () -> Unit) {
    var name by remember { mutableStateOf("") }
    var place by remember { mutableStateOf("") }
    var comment by remember { mutableStateOf("") }
    var at by remember { mutableLongStateOf((System.currentTimeMillis() / 60_000 + 120) * 60_000) }
    val items = view.getJSONArray("items").strings()
    val places = view.getJSONArray("locations").strings()
    val popular = view.list("popular")
    val preview = remember(at, view) { Core.ask("preview", "at" to at) }
    fun hints(typed: String, all: List<String>) = all.filter { it.contains(typed.trim(), true) && it != typed.trim() }.take(8)
    fun change(edit: Calendar.() -> Unit) { at = Calendar.getInstance().apply { timeInMillis = at; edit() }.timeInMillis }
    fun daysAhead(n: Int) = change {
        val t = Calendar.getInstance().apply { add(Calendar.DATE, n) }
        set(t.get(Calendar.YEAR), t.get(Calendar.MONTH), t.get(Calendar.DATE))
    }

    Page {
        Title("Новый будильник", done)
        Button(
            voice, Modifier.fillMaxWidth().heightIn(min = 56.dp), shape = RoundedCornerShape(10.dp), colors = ButtonDefaults.buttonColors(P.paper, P.ink),
        ) {
            Icon1(R.drawable.ic_mic, null, P.ink)
            Spacer(Modifier.width(10.dp))
            T("Сказать голосом", bold = true, color = P.ink)
        }
        PhotoButtons(ui, photos)
        Panel {
            Caption("Название")
            Field(name, { name = it }, "Сыр моцарелла")
            Chips(if (name.isBlank()) popular.map { it.getString("name") }.ifEmpty { items.take(8) } else hints(name, items)) { n ->
                name = n
                popular.find { it.getString("name") == n }?.getString("loc")?.takeIf { it.isNotEmpty() }?.let { place = it }
            }
            Caption("Место хранения")
            Field(place, { place = it }, "Холодильник 1")
            Chips(if (place.isBlank()) places.take(8) else hints(place, places)) { place = it }
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Column(Modifier.weight(1.4f), Arrangement.spacedBy(8.dp)) {
                    Caption("Дата списания")
                    Secondary(date(at, "dd.MM.yyyy, EE"), Modifier.fillMaxWidth()) {
                        val c = Calendar.getInstance().apply { timeInMillis = at }
                        DatePickerDialog(ui.context, { _, y, m, d -> change { set(y, m, d) } }, c.get(Calendar.YEAR), c.get(Calendar.MONTH), c.get(Calendar.DATE)).show()
                    }
                }
                Column(Modifier.weight(1f), Arrangement.spacedBy(8.dp)) {
                    Caption("Время")
                    Secondary(date(at, "HH:mm"), Modifier.fillMaxWidth()) {
                        val c = Calendar.getInstance().apply { timeInMillis = at }
                        TimePickerDialog(ui.context, { _, h, m -> change { set(Calendar.HOUR_OF_DAY, h); set(Calendar.MINUTE, m) } }, c.get(Calendar.HOUR_OF_DAY), c.get(Calendar.MINUTE), true).show()
                    }
                }
            }
            val days = listOf("Сегодня" to 0, "Завтра" to 1, "+2 дня" to 2, "+3 дня" to 3, "+5 дней" to 5, "+7 дней" to 7)
            val chosen = date(at, "yyyyMMdd")
            Chips(days.map { it.first }, { n -> date(Calendar.getInstance().apply { add(Calendar.DATE, days.first { it.first == n }.second) }.timeInMillis, "yyyyMMdd") == chosen }) { n -> daysAhead(days.first { it.first == n }.second) }
            Chips(listOf(1, 2, 4, 6, 12, 24).map { "+$it ч" }) { n -> at = (System.currentTimeMillis() / 60_000 + n.filter(Char::isDigit).toLong() * 60) * 60_000 }
            Caption("Комментарий (необязательно)")
            Field(comment, { comment = it }, "Например: открытая упаковка")
            T(preview.getString("text"), size = 15.sp, color = if (preview.getBoolean("warn")) P.soon else P.second)
            Primary("Создать будильник", Modifier.fillMaxWidth(), name.isNotBlank()) {
                if (ui.change("add", "name" to name, "location" to place, "comment" to comment, "at" to at)) done()
            }
        }
    }
}

@Composable
private fun PhotoButtons(ui: Ui, photos: (List<Uri>) -> Unit) {
    val target = remember {
        val f = File(ui.context.cacheDir, "shared/camera.jpg").apply { parentFile?.mkdirs() }
        FileProvider.getUriForFile(ui.context, "${ui.context.packageName}.files", f)
    }
    val camera = rememberLauncherForActivityResult(ActivityResultContracts.TakePicture()) { if (it) photos(listOf(target)) }
    fun shoot() = try { camera.launch(target) } catch (_: android.content.ActivityNotFoundException) { ui.toast("На телефоне нет камеры") }
    val allow = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) {
        if (it) shoot() else ui.toast("Без доступа к камере снять не получится. Разрешите его в настройках телефона")
    }
    val gallery = rememberLauncherForActivityResult(ActivityResultContracts.PickMultipleVisualMedia(10)) { photos(it) }
    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        Secondary("Фото", Modifier.weight(1f), R.drawable.ic_camera) {
            // Программа сканирует QR-коды, поэтому система требует доступ к камере и для обычного фото.
            if (ContextCompat.checkSelfPermission(ui.context, Manifest.permission.CAMERA) == PackageManager.PERMISSION_GRANTED) shoot()
            else allow.launch(Manifest.permission.CAMERA)
        }
        Secondary("Из галереи", Modifier.weight(1f), R.drawable.ic_image) { gallery.launch(PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageOnly)) }
    }
}

// ---------- голос ----------

@Composable
private fun VoiceScreen(ui: Ui, done: () -> Unit) {
    val drafts = remember { mutableStateListOf<JSONObject>() }
    var phrase by remember { mutableStateOf("") }
    // Черновики до этого номера получены из прошлых фраз, правка текста их не трогает.
    var base by remember { mutableIntStateOf(0) }

    fun understand(phrases: List<String>, edited: Boolean) {
        if (!edited) base = drafts.size
        while (drafts.size > base) drafts.removeAt(drafts.lastIndex)
        val r = Core.ask("speech", "phrases" to JSONArray(phrases))
        if (!edited) phrase = r.getString("phrase")
        drafts += r.list("drafts")
    }

    val recognizer = rememberLauncherForActivityResult(ActivityResultContracts.StartActivityForResult()) { result ->
        val said = result.data?.getStringArrayListExtra(RecognizerIntent.EXTRA_RESULTS)?.filter { it.isNotBlank() }.orEmpty()
        if (said.isNotEmpty()) understand(said, false)
    }
    fun listen() {
        val i = Intent(RecognizerIntent.ACTION_RECOGNIZE_SPEECH)
            .putExtra(RecognizerIntent.EXTRA_LANGUAGE_MODEL, RecognizerIntent.LANGUAGE_MODEL_FREE_FORM)
            .putExtra(RecognizerIntent.EXTRA_LANGUAGE, "ru-RU")
            .putExtra(RecognizerIntent.EXTRA_MAX_RESULTS, 5)
            .putExtra(RecognizerIntent.EXTRA_PROMPT, "Продукт, место, срок")
        try { recognizer.launch(i) } catch (_: android.content.ActivityNotFoundException) { ui.toast("Распознавания речи нет: продиктуйте фразу с клавиатуры") }
    }
    LaunchedEffect(Unit) { listen() }

    Page {
        Title("Голосом", done)
        Panel {
            Caption("Вы сказали")
            Field(phrase, { phrase = it; understand(listOf(it), true) }, "Тесто, пекарский стол, завтра в 14:00")
            if (phrase.isBlank()) {
                T("Назовите продукт, место и срок. Можно несколько продуктов подряд", size = 15.sp, color = P.second)
                T("«Сыр, холодильник один, через двое суток»\n«Тесто завтра в два часа дня, потом курица послезавтра в десять утра»", size = 15.sp, color = P.second)
            }
            Secondary(if (drafts.isEmpty()) "Сказать" else "Сказать ещё", Modifier.fillMaxWidth(), R.drawable.ic_mic) { listen() }
        }
        if (drafts.isNotEmpty()) {
            Panel {
                drafts.forEachIndexed { i, d ->
                    if (i > 0) HorizontalDivider(color = P.line)
                    DraftEditor(d, "Срок не назван, впишите дату и время") { key, value -> drafts[i] = JSONObject(d.toString()).put(key, value) }
                }
            }
            val n = drafts.count { it.getBoolean("on") }
            Primary(if (n == 0) "Выберите будильники" else "Создать: $n", Modifier.fillMaxWidth(), n > 0) {
                if (ui.change("add_drafts", "drafts" to JSONArray(drafts.toList()))) done()
            }
        }
    }
}

// ---------- фото ----------

private class Shot(val result: Ocr.Result?, drafts: List<JSONObject>) {
    val drafts = mutableStateListOf<JSONObject>().apply { addAll(drafts) }
}

@Composable
private fun PhotoScreen(ui: Ui, photos: List<Uri>, manual: () -> Unit, done: () -> Unit) {
    val shots = remember(photos) { mutableStateListOf<Shot>() }
    var left by remember(photos) { mutableIntStateOf(photos.size) }
    LaunchedEffect(photos) {
        for (uri in photos) {
            // Наша картинка со списком точнее распознавания: данные лежат внутри неё.
            val ours = withContext(Dispatchers.IO) {
                try {
                    val f = copy(ui.context, uri)
                    Core.ask("import", "path" to f.path).optString("text").ifEmpty { null }
                } catch (_: Exception) { null }
            }
            if (ours != null) {
                Alarms.refresh(ui.context)
                ui.toast(ours)
            } else {
                val r = Ocr.read(ui.context, uri)
                shots += Shot(r, r?.let { Core.ask("photo", "lines" to it.lines).list("drafts") } ?: emptyList())
            }
            left--
        }
        if (shots.isEmpty()) done()
    }
    Page {
        Title("Из фото", done)
        if (left > 0) Row(horizontalArrangement = Arrangement.spacedBy(12.dp), verticalAlignment = Alignment.CenterVertically) {
            CircularProgressIndicator(Modifier.size(20.dp), P.paper, 2.dp)
            T(if (left == 1) "Читаем фото" else "Читаем фото, осталось $left", color = P.second)
        } else if (shots.any { it.drafts.isNotEmpty() }) T("Сверьте с фото: распознавание может ошибиться в цифрах", size = 15.sp, color = P.second)
        for (s in shots) Panel {
            if (s.result == null) {
                T("Не удалось открыть фото", bold = true)
                return@Panel
            }
            Image(s.result.image.asImageBitmap(), "Снимок", Modifier.fillMaxWidth().heightIn(max = 260.dp).clip(RoundedCornerShape(8.dp)), contentScale = ContentScale.Fit)
            if (s.drafts.isEmpty()) {
                T("Сроков на фото не нашли", bold = true)
                T("Снимите ближе, ровно и без бликов. Лучше всего читается печатный текст, рукописный почти не читается", size = 15.sp)
                if (s.result.text.isNotEmpty()) {
                    Caption("Что удалось прочитать")
                    T(s.result.text, size = 14.sp, lines = 10)
                }
                Secondary("Заполнить вручную", onClick = manual)
            }
            s.drafts.forEachIndexed { i, d ->
                if (i > 0) HorizontalDivider(color = P.line)
                DraftEditor(d, "Впишите дату и время с фото") { key, value -> s.drafts[i] = JSONObject(d.toString()).put(key, value) }
            }
        }
        val all = shots.flatMap { it.drafts }
        val n = all.count { it.getBoolean("on") }
        if (left == 0 && all.isNotEmpty()) Primary(if (n == 0) "Выберите будильники" else "Создать: $n", Modifier.fillMaxWidth(), n > 0) {
            if (ui.change("add_drafts", "drafts" to JSONArray(all))) done()
        }
    }
}

@Composable
private fun DraftEditor(d: JSONObject, missing: String, set: (String, Any) -> Unit) {
    val on = d.getBoolean("on")
    val digits = KeyboardOptions(keyboardType = KeyboardType.Phone)
    Row(verticalAlignment = Alignment.CenterVertically) {
        Checkbox(on, { set("on", it) }, Modifier.offset(x = (-8).dp), colors = CheckboxDefaults.colors(P.paper, P.edge, P.ink))
        Field(d.getString("name"), { set("name", it) }, "Продукт", Modifier.weight(1f), on)
    }
    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        Field(d.getString("date"), { set("date", it) }, "ДД.ММ.ГГГГ", Modifier.weight(1.4f), on, digits)
        Field(d.getString("time"), { set("time", it) }, "ЧЧ:ММ", Modifier.weight(1f), on, digits)
    }
    Field(d.getString("location"), { set("location", it) }, "Место хранения", enabled = on)
    val note = if (d.getString("date").isBlank() || d.getString("time").isBlank()) missing else d.getString("note")
    if (on && note.isNotEmpty()) T(note, size = 14.sp, color = P.soon)
}

private fun copy(c: Context, uri: Uri): File {
    val f = File(c.cacheDir, "import.tmp")
    (c.contentResolver.openInputStream(uri) ?: throw CoreError("Файл не открылся")).use { a -> f.outputStream().use { a.copyTo(it) } }
    return f
}

// ---------- отчёты ----------

@Composable
private fun ReportsScreen(ui: Ui, version: Int) {
    var offset by remember { mutableIntStateOf(0) }
    val r = remember(version, offset) { Core.ask("report", "offset" to offset) }
    var open by remember { mutableStateOf<JSONObject?>(null) }
    LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(start = 16.dp, end = 16.dp, bottom = 24.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        item { Title("Отчёты") }
        item {
            Row(verticalAlignment = Alignment.CenterVertically) {
                IconButton({ offset++ }, enabled = !r.getBoolean("last")) { Icon1(R.drawable.ic_chevron_left, "Предыдущий день", if (r.getBoolean("last")) P.edge else P.text) }
                T(r.getString("day"), Modifier.weight(1f), size = 18.sp, bold = true, align = TextAlign.Center)
                IconButton({ offset-- }, enabled = offset > 0) { Icon1(R.drawable.ic_chevron_right, "Следующий день", if (offset > 0) P.text else P.edge) }
            }
        }
        item {
            Panel {
                for (pair in r.list("counts").chunked(2)) Row {
                    for (c in pair) Column(Modifier.weight(1f)) {
                        val n = c.getInt("n")
                        T("$n", size = 28.sp, bold = true, color = if (n > 0) classColor(c.getString("class"), P.text) else P.text)
                        T(c.getString("label"), size = 14.sp, color = P.second)
                    }
                }
            }
        }
        val rows = r.list("rows")
        if (rows.isEmpty()) item { T("За этот день записей нет", Modifier.fillMaxWidth().padding(top = 40.dp), color = P.second, align = TextAlign.Center) }
        items(rows, { it.getString("id") }) { a ->
            val active = a.getString("class") == "notdone"
            AlarmRow(a, a.getString("note") to classColor(a.getString("class"), P.second), a.getString("amount").takeIf { !active }, if (active) ({ open = a }) else null)
        }
        item { T("Записи хранятся 14 дней", Modifier.padding(top = 8.dp), size = 14.sp, color = P.muted) }
    }
    open?.let { WriteOff(ui, it) { open = null } }
}

private fun classColor(c: String, other: androidx.compose.ui.graphics.Color) = when (c) {
    "late" -> P.soon
    "notdone" -> P.bad
    else -> other
}

// ---------- настройки ----------

@Composable
private fun SettingsScreen(ui: Ui, view: JSONObject) {
    val c = ui.context
    val s = view.getJSONObject("settings")
    val sound = remember { Sound(c) }
    DisposableEffect(Unit) { onDispose { sound.release() } }
    var russian by remember { mutableStateOf<Boolean?>(null) }
    LaunchedEffect(view) { russian = sound.hasRussian() }
    fun set(vararg p: Pair<String, Any?>) = ui.change("settings", "set" to JSONObject(p.toMap()))
    fun start(i: Intent) = try { c.startActivity(i) } catch (_: Exception) { ui.toast("Откройте этот раздел в настройках телефона") }

    Page {
        Title("Настройки")
        SyncPanel(ui, view.getJSONObject("sync"))
        Panel("Голос и звук") {
            if (russian == false) {
                T("Русский голос не установлен, продукты не будут названы вслух", size = 15.sp, color = P.soon)
                Secondary("Настройки синтеза речи") { start(Intent("com.android.settings.TTS_SETTINGS")) }
            }
            Toggle("Озвучивать", s.getBoolean("speak")) { set("speak" to it) }
            Toggle("Звуковой сигнал", s.getBoolean("soundOn")) { set("soundOn" to it) }
            Caption("Сигнал")
            val sounds = view.list("sounds")
            Chips(sounds.map { it.getString("name") }, { n -> sounds.first { it.getString("name") == n }.getString("id") == s.getString("sound") }) { n ->
                val id = sounds.first { it.getString("name") == n }.getString("id")
                if (set("sound" to id)) sound.play(JSONObject(s.toString()).put("sound", id), null, null)
            }
            Level("Громкость", s.getDouble("volume"), 0f..1f, { "${(it * 100).toInt()}%" }) { set("volume" to it) }
            Level("Скорость речи", s.getDouble("rate"), .6f..1.6f, { "%.2f".format(Locale.US, it) }) { set("rate" to it) }
            T("Звучит как будильник, даже в беззвучном режиме. Общую громкость будильника меняйте кнопками телефона", size = 14.sp, color = P.second)
            Secondary("Проверить", Modifier.fillMaxWidth()) {
                sound.play(s, "expired".takeIf { s.getBoolean("speak") }, "Внимание! Истёк срок: сыр моцарелла, холодильник 1. Спишите.".takeIf { s.getBoolean("speak") }, s.getBoolean("soundOn"))
            }
        }
        Panel("Свои записи") {
            T("Звучат вместо голоса телефона", size = 14.sp, color = P.second)
            Recording(ui, sound, s, "expired", "Срок истёк")
            Recording(ui, sound, s, "soon", "Скоро истекает")
        }
        Rules(s) { if (set(*it)) ui.toast("Правила сохранены") }
        ListEditor(ui, "Сырьё и продукты", "items", view.getJSONArray("items").strings(), "Добавить продукт")
        ListEditor(ui, "Места хранения", "locations", view.getJSONArray("locations").strings(), "Добавить место")
        DataPanel(ui, view.getJSONObject("sync").getBoolean("on"))
        T("Версия ${BuildVersion.name(c)}", size = 14.sp, color = P.muted)
    }
}

object BuildVersion {
    fun name(c: Context): String = c.packageManager.getPackageInfo(c.packageName, 0).versionName ?: ""
}

@Composable
private fun Level(title: String, value: Double, range: ClosedFloatingPointRange<Float>, show: (Float) -> String, save: (Double) -> Unit) {
    var v by remember(value) { mutableFloatStateOf(value.toFloat()) }
    Row(Modifier.fillMaxWidth().padding(top = 8.dp), Arrangement.SpaceBetween) {
        T(title, size = 14.sp, color = P.second)
        T(show(v), size = 14.sp)
    }
    Slider(v, { v = it }, valueRange = range, onValueChangeFinished = { save(Math.round(v * 20) / 20.0) }, colors = SliderDefaults.colors(P.paper, P.second, inactiveTrackColor = P.raised))
}

@Composable
private fun Recording(ui: Ui, sound: Sound, s: JSONObject, kind: String, title: String) {
    val file = remember { Sound.recording(ui.context, kind) }
    var has by remember { mutableStateOf(file.exists()) }
    val pick = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        if (uri != null) try {
            copy(ui.context, uri).copyTo(file, true)
            has = true
            ui.toast("Запись сохранена")
        } catch (_: Exception) { ui.toast("Не удалось загрузить запись") }
    }
    Caption(title)
    Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
        Secondary(if (has) "Заменить" else "Загрузить") { pick.launch(arrayOf("audio/*")) }
        if (has) {
            Secondary("Слушать") { sound.play(s, kind, null, false) }
            Quiet("Удалить", color = P.bad) { file.delete(); has = false }
        }
    }
}

@Composable
private fun Rules(s: JSONObject, save: (Array<Pair<String, Any?>>) -> Unit) = Panel("Правила") {
    val key = s.toString()
    var name by remember(key) { mutableStateOf(s.getString("pizzeria")) }
    var hours by remember(key) { mutableStateOf(s.getBoolean("hoursOn")) }
    var open by remember(key) { mutableStateOf(s.getString("open")) }
    var close by remember(key) { mutableStateOf(s.getString("close")) }
    var advance by remember(key) { mutableStateOf(s.getInt("advanceMin").toString()) }
    var repeat by remember(key) { mutableStateOf(s.getInt("repeatSec").toString()) }
    val digits = KeyboardOptions(keyboardType = KeyboardType.Number)
    val time = KeyboardOptions(keyboardType = KeyboardType.Phone)
    Caption("Название пиццерии")
    Field(name, { name = it }, "Моя пиццерия")
    Toggle("Учитывать часы работы", hours) { hours = it }
    if (hours) {
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            Column(Modifier.weight(1f), Arrangement.spacedBy(8.dp)) { Caption("Открытие"); Field(open, { open = it }, "10:00", keyboard = time) }
            Column(Modifier.weight(1f), Arrangement.spacedBy(8.dp)) { Caption("Закрытие"); Field(close, { close = it }, "23:00", keyboard = time) }
        }
        T("Если срок выпадает на закрытое время, будильник сработает к предыдущему закрытию", size = 14.sp, color = P.second)
    }
    Caption("Предупреждать заранее, минут")
    Field(advance, { advance = it.filter(Char::isDigit).take(4) }, "30", keyboard = digits)
    Caption("Повторять голос каждые, секунд")
    Field(repeat, { repeat = it.filter(Char::isDigit).take(4) }, "60", keyboard = digits)
    Primary("Сохранить", Modifier.fillMaxWidth().padding(top = 4.dp)) {
        save(arrayOf("pizzeria" to name.trim().ifEmpty { "Моя пиццерия" }, "hoursOn" to hours, "open" to open.trim(), "close" to close.trim(), "advanceMin" to (advance.toIntOrNull() ?: 0), "repeatSec" to (repeat.toIntOrNull() ?: 60)))
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun ListEditor(ui: Ui, title: String, list: String, values: List<String>, hint: String) = Panel(title) {
    var new by remember { mutableStateOf("") }
    FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        for (v in values) Row(
            Modifier.heightIn(min = 40.dp).clip(RoundedCornerShape(6.dp)).background(P.raised).clickable(onClickLabel = "Удалить из списка") { ui.change("list_remove", "list" to list, "value" to v) }.padding(horizontal = 12.dp),
            Arrangement.spacedBy(8.dp), Alignment.CenterVertically,
        ) {
            T(v, size = 15.sp)
            Icon(androidx.compose.ui.res.painterResource(R.drawable.ic_x), null, Modifier.size(16.dp), P.second)
        }
    }
    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        Field(new, { new = it }, hint, Modifier.weight(1f))
        Secondary("Добавить", enabled = new.isNotBlank()) { ui.change("list_add", "list" to list, "value" to new.trim()); new = "" }
    }
}

/** Подключение к главному компьютеру по QR-коду. */
@Composable
private fun SyncPanel(ui: Ui, sync: JSONObject) = Panel("Общий список") {
    val scope = rememberCoroutineScope()
    var busy by remember { mutableStateOf(false) }
    var code by remember { mutableStateOf("") }
    var error by remember { mutableStateOf<String?>(null) }
    fun join(text: String) {
        if (busy) return
        busy = true
        error = null
        scope.launch {
            error = Sync.run(ui.context, text)
            busy = false
            if (error == null) { code = ""; ui.toast("Список теперь общий") }
        }
    }
    val scan = rememberLauncherForActivityResult(ScanContract()) { r -> r.contents?.let { join(it) } }
    fun openScanner() = scan.launch(ScanOptions().setDesiredBarcodeFormats(ScanOptions.QR_CODE).setBeepEnabled(false).setOrientationLocked(false).setPrompt("Наведите на код на экране компьютера"))

    if (sync.getBoolean("on")) {
        if (sync.isNull("error")) T("Подключено к главному компьютеру")
        else T(sync.getString("error"), size = 15.sp, color = P.soon)
        if (!sync.isNull("seen")) T("Последний обмен: ${sync.getString("seen")}", size = 14.sp, color = P.second)
        T("Когда программа свёрнута, телефон проверяет список раз в 15 минут и перед каждым звонком", size = 14.sp, color = P.second)
        Row(horizontalArrangement = Arrangement.spacedBy(16.dp)) {
            if (!sync.isNull("error")) Secondary("Сканировать код", icon = R.drawable.ic_scan_qr_code) { openScanner() }
            Quiet("Отключиться", color = P.bad) { Sync.off(ui.context) }
        }
    } else {
        T("Будильники и отчёты станут общими для компьютера и телефонов в одной сети Wi-Fi. Спишете на одном, замолчат все", size = 15.sp, color = P.second)
        T("На компьютере: Настройки > Общий список > Сделать этот компьютер главным", size = 15.sp)
        Secondary(if (busy) "Подключаемся" else "Сканировать код", Modifier.fillMaxWidth(), R.drawable.ic_scan_qr_code, !busy) { openScanner() }
        Caption("Или вставьте код текстом")
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            Field(code, { code = it }, "EXPIRY1", Modifier.weight(1f))
            Secondary("Подключить", enabled = !busy && code.isNotBlank()) { join(code) }
        }
    }
    error?.let { T(it, size = 15.sp, color = P.soon) }
}

@Composable
private fun DataPanel(ui: Ui, synced: Boolean) = Panel("Данные") {
    var ask by remember { mutableStateOf<Pair<String, () -> Unit>?>(null) }
    val export = rememberLauncherForActivityResult(ActivityResultContracts.CreateDocument("application/json")) { uri ->
        if (uri != null) try {
            val f = File(ui.context.cacheDir, "export.json")
            Core.ask("export", "path" to f.path)
            ui.context.contentResolver.openOutputStream(uri)!!.use { o -> f.inputStream().use { it.copyTo(o) } }
            ui.toast("Данные сохранены в файл")
        } catch (_: Exception) { ui.toast("Не удалось записать файл") }
    }
    val import = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        if (uri != null) try {
            val f = copy(ui.context, uri)
            val r = Core.ask("import", "path" to f.path)
            if (r.has("ask")) ask = "Заменить текущие данные данными из файла? Будильников в файле: ${r.getInt("ask")}" to { ui.change("import", "path" to f.path, "replace" to true); Unit }
            else { Alarms.refresh(ui.context); ui.toast(r.optString("text")) }
        } catch (e: Exception) { ui.toast(e.message ?: "Файл не открылся") }
    }
    T((if (synced) "" else "Хранятся только на этом телефоне. ") + "Файл подходит и для программы на компьютере", size = 14.sp, color = P.second)
    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        Secondary("Экспорт", Modifier.weight(1f)) { export.launch("expiry-alarm-${date(System.currentTimeMillis(), "yyyy-MM-dd")}.json") }
        Secondary("Импорт", Modifier.weight(1f)) { import.launch(arrayOf("application/json", "image/png", "text/*", "application/octet-stream")) }
    }
    Quiet("Удалить все данные", color = P.bad) {
        ask = "Удалить все будильники, отчёты, настройки и записи на этом телефоне? Вернуть их будет нельзя. Общий список отключится" to {
            for (k in listOf("expired", "soon")) Sound.recording(ui.context, k).delete()
            ui.change("reset"); Unit
        }
    }
    ask?.let { (text, act) ->
        Dialog({ ask = null }) {
            Column(Modifier.clip(RoundedCornerShape(18.dp)).background(P.panel).border(1.dp, P.line, RoundedCornerShape(18.dp)).padding(20.dp), Arrangement.spacedBy(16.dp)) {
                T(text)
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    Secondary("Отмена", Modifier.weight(1f)) { ask = null }
                    Secondary("Продолжить", Modifier.weight(1f), color = P.bad) { act(); ask = null }
                }
            }
        }
    }
}
