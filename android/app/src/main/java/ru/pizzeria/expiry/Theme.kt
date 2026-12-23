package ru.pizzeria.expiry

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsFocusedAsState
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.border
import androidx.compose.material3.*
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.Font
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.TextUnit
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

/** Те же цвета, что на компьютере: графит, один акцент и бумага для наклеек. */
object P {
    val bg = Color(0xFF141415)
    val top = Color(0xFF0F0F10)
    val panel = Color(0xFF19191B)
    val raised = Color(0xFF232325)
    val line = Color(0xFF2B2B2D)
    val edge = Color(0xFF4A4A4E)
    val text = Color(0xFFEDEDED)
    val second = Color(0xFFA1A1A6)
    val muted = Color(0xFF8B8B91)
    val accent = Color(0xFFC44F00)
    val soon = Color(0xFFE3A92B)
    val bad = Color(0xFFF06A6D)
    val paper = Color(0xFFF3EEE3)
    val paperLine = Color(0xFFC9C1B0)
    val ink = Color(0xFF1F1B16)
    val ink2 = Color(0xFF5E554A)
    val inkRed = Color(0xFFB0251C)
}

val Sans = FontFamily(Font(R.font.fira_regular), Font(R.font.fira_medium, FontWeight.Medium))
/** Узкий шрифт, как на маркировочных этикетках. */
val LabelFont = FontFamily(Font(R.font.fira_label))

@Composable
fun AppTheme(content: @Composable () -> Unit) {
    val colors = darkColorScheme(
        primary = P.paper, onPrimary = P.ink, secondary = P.paper, background = P.bg, onBackground = P.text,
        surface = P.panel, onSurface = P.text, onSurfaceVariant = P.second, outline = P.edge, outlineVariant = P.line,
        surfaceContainer = P.top, surfaceContainerHigh = P.panel, surfaceContainerHighest = P.raised,
        secondaryContainer = P.raised, onSecondaryContainer = P.text, error = P.bad,
    )
    MaterialTheme(colorScheme = colors) {
        CompositionLocalProvider1(content)
    }
}

@Composable
private fun CompositionLocalProvider1(content: @Composable () -> Unit) {
    val style = TextStyle(fontFamily = Sans, fontSize = 16.sp, lineHeight = 22.sp, color = P.text)
    androidx.compose.runtime.CompositionLocalProvider(LocalTextStyle provides style, LocalContentColor provides P.text, content = content)
}

@Composable
fun T(
    text: String,
    modifier: Modifier = Modifier,
    size: TextUnit = 16.sp,
    color: Color = P.text,
    bold: Boolean = false,
    label: Boolean = false,
    lines: Int = Int.MAX_VALUE,
    align: TextAlign = TextAlign.Start,
) = Text(
    text, modifier, color = color, fontSize = size, lineHeight = size * 1.3f, maxLines = lines, overflow = TextOverflow.Ellipsis, textAlign = align,
    fontFamily = if (label) LabelFont else Sans, fontWeight = if (bold) FontWeight.Medium else FontWeight.Normal,
)

@Composable
fun Icon1(id: Int, about: String?, color: Color = P.text) = Icon(painterResource(id), about, Modifier.size(24.dp), tint = color)

/** Главное действие экрана. */
@Composable
fun Primary(text: String, modifier: Modifier = Modifier, enabled: Boolean = true, onClick: () -> Unit) = Button(
    onClick, modifier.heightIn(min = 52.dp), enabled, RoundedCornerShape(10.dp),
    ButtonDefaults.buttonColors(P.accent, Color.White, P.accent.copy(alpha = .45f), Color.White.copy(alpha = .6f)),
    contentPadding = PaddingValues(horizontal = 20.dp),
) { Text(text, fontFamily = Sans, fontWeight = FontWeight.Medium, fontSize = 16.sp, maxLines = 1) }

@Composable
fun Secondary(text: String, modifier: Modifier = Modifier, icon: Int? = null, enabled: Boolean = true, color: Color = P.text, onClick: () -> Unit) = Button(
    onClick, modifier.heightIn(min = 48.dp), enabled, RoundedCornerShape(10.dp),
    ButtonDefaults.buttonColors(P.raised, color, P.raised.copy(alpha = .5f), color.copy(alpha = .5f)),
    border = BorderStroke(1.dp, P.line), contentPadding = PaddingValues(horizontal = 16.dp),
) {
    if (icon != null) {
        Icon(painterResource(icon), null, Modifier.size(20.dp))
        Spacer(Modifier.width(8.dp))
    }
    Text(text, fontFamily = Sans, fontSize = 16.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
}

@Composable
fun Quiet(text: String, modifier: Modifier = Modifier, color: Color = P.text, onClick: () -> Unit) =
    TextButton(onClick, modifier.heightIn(min = 48.dp), contentPadding = PaddingValues(horizontal = 4.dp)) {
        Text(text, fontFamily = Sans, fontSize = 16.sp, color = color)
    }

/** Вариант выбора: выбранный выглядит как наклейка. */
@Composable
fun Choice(text: String, on: Boolean, modifier: Modifier = Modifier, onClick: () -> Unit) = Box(
    modifier.heightIn(min = 40.dp).clip(RoundedCornerShape(6.dp)).background(if (on) P.paper else P.raised).clickable(onClick = onClick).padding(horizontal = 12.dp, vertical = 8.dp),
    contentAlignment = Alignment.Center,
) { T(text, size = 15.sp, color = if (on) P.ink else P.text, align = TextAlign.Center) }

@OptIn(ExperimentalLayoutApi::class)
@Composable
fun Chips(names: List<String>, on: (String) -> Boolean = { false }, pick: (String) -> Unit) {
    if (names.isEmpty()) return
    FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        for (n in names) Choice(n, on(n)) { pick(n) }
    }
}

@Composable
fun Field(
    value: String,
    set: (String) -> Unit,
    hint: String,
    modifier: Modifier = Modifier.fillMaxWidth(),
    enabled: Boolean = true,
    keyboard: KeyboardOptions = KeyboardOptions(capitalization = KeyboardCapitalization.Sentences),
) {
    val source = remember { MutableInteractionSource() }
    val focus by source.collectIsFocusedAsState()
    BasicTextField(
        value, set, modifier, enabled, singleLine = true, interactionSource = source, keyboardOptions = keyboard,
        cursorBrush = SolidColor(P.paper),
        textStyle = TextStyle(fontFamily = Sans, fontSize = 16.sp, color = if (enabled) P.text else P.muted),
        decorationBox = { inner ->
            Box(
                Modifier.heightIn(min = 48.dp).clip(RoundedCornerShape(10.dp)).background(P.raised)
                    .border(1.dp, if (focus) P.paper else P.line, RoundedCornerShape(10.dp)).padding(horizontal = 14.dp),
                contentAlignment = Alignment.CenterStart,
            ) {
                if (value.isEmpty()) T(hint, color = P.muted, lines = 1)
                inner()
            }
        },
    )
}

@Composable
fun Caption(text: String) = T(text, Modifier.padding(top = 8.dp), size = 14.sp, color = P.second)

@Composable
fun Panel(title: String? = null, content: @Composable ColumnScope.() -> Unit) = Column(
    Modifier.fillMaxWidth().clip(RoundedCornerShape(14.dp)).background(P.panel).border(1.dp, P.line, RoundedCornerShape(14.dp)).padding(16.dp),
    Arrangement.spacedBy(8.dp),
) {
    if (title != null) T(title, size = 18.sp, bold = true)
    content()
}

@Composable
fun Toggle(text: String, on: Boolean, set: (Boolean) -> Unit) = Row(
    Modifier.fillMaxWidth().heightIn(min = 48.dp).clickable { set(!on) }, verticalAlignment = Alignment.CenterVertically,
) {
    T(text, Modifier.weight(1f))
    Switch(on, set, colors = SwitchDefaults.colors(checkedTrackColor = P.paper, checkedThumbColor = P.ink, uncheckedTrackColor = P.raised, uncheckedThumbColor = P.second, uncheckedBorderColor = P.edge))
}
