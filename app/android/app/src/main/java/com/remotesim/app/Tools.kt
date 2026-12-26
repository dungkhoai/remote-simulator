package com.remotesim.app

import android.graphics.Bitmap
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.detectDragGestures
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.BottomAppBar
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.FilledIconButton
import androidx.compose.material3.FilterChip
import androidx.compose.material3.ListItem
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.PathEffect
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.layout.layout
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import org.json.JSONObject
import kotlin.math.abs
import kotlin.math.hypot
import kotlin.math.roundToInt

// ── Đo ──────────────────────────────────────────────────────────────

enum class MeasureMode { Ruler, Color, Grid }

/** Lớp đo nằm trên hình trực tiếp. Mọi số đo tính bằng point (iOS) hoặc dp (Android). */
@Composable fun MeasureOverlay(sim: SimSession, mode: MeasureMode, modifier: Modifier) = BoxWithConstraints(modifier) {
    val w = constraints.maxWidth.toFloat()
    val h = constraints.maxHeight.toFloat()
    when (mode) {
        MeasureMode.Grid -> Canvas(Modifier.fillMaxSize()) {
            val step = size.width / sim.points.width * 8
            fun line(i: Int, a: Offset, b: Offset) = drawLine(MarkRed.copy(alpha = if (i % 5 == 0) 0.6f else 0.25f), a, b, if (i % 5 == 0) 2f else 1f)
            for (i in 0..(size.width / step).toInt()) line(i, Offset(i * step, 0f), Offset(i * step, size.height))
            for (i in 0..(size.height / step).toInt()) line(i, Offset(0f, i * step), Offset(size.width, i * step))
        }
        MeasureMode.Ruler -> Ruler(sim, w, h)
        MeasureMode.Color -> ColorPicker(sim, w, h)
    }
}

/** Đặt giữa điểm `at` (pixel), không cho tràn ra ngoài khung rộng `w`. */
private fun Modifier.centered(at: Offset, w: Float) = layout { m, c ->
    val p = m.measure(c.copy(minWidth = 0, minHeight = 0))
    layout(0, 0) { p.place((at.x - p.width / 2).roundToInt().coerceIn(0, (w.toInt() - p.width).coerceAtLeast(0)), (at.y - p.height / 2).roundToInt()) }
}

@Composable private fun Ruler(sim: SimSession, w: Float, h: Float) {
    var a by remember { mutableStateOf(Offset(0.25f, 0.4f)) }
    var b by remember { mutableStateOf(Offset(0.75f, 0.5f)) }
    fun px(o: Offset) = Offset(o.x * w, o.y * h)
    Canvas(Modifier.fillMaxSize()) {
        val r = between(px(a), px(b))
        drawRect(MarkRed.copy(alpha = 0.08f), r.topLeft, r.size)
        drawRect(MarkRed, r.topLeft, r.size, style = Stroke(1.dp.toPx()))
        drawLine(MarkRed, px(a), px(b), 1.dp.toPx(), pathEffect = PathEffect.dashPathEffect(floatArrayOf(4.dp.toPx(), 3.dp.toPx())))
        listOf(a, b).forEach { drawCircle(MarkRed, 13.dp.toPx(), px(it), style = Stroke(2.dp.toPx())); drawCircle(MarkRed, 1.5.dp.toPx(), px(it)) }
    }
    Handle(px(a), w, h) { a = it }
    Handle(px(b), w, h) { b = it }
    val x = abs(a.x - b.x) * sim.points.width
    val y = abs(a.y - b.y) * sim.points.height
    Tag(px(Offset(0.5f, minOf(a.y, b.y))), w, h) { Text(stringResource(R.string.size_label, x, y, hypot(x, y), sim.unitName), fontWeight = FontWeight.Bold, style = MaterialTheme.typography.bodyMedium) }
}
@Composable private fun Handle(at: Offset, w: Float, h: Float, onMove: (Offset) -> Unit) {
    val now by rememberUpdatedState(at)
    Box(Modifier.offset { IntOffset((now.x - 24.dp.toPx()).roundToInt(), (now.y - 24.dp.toPx()).roundToInt()) }.size(48.dp).pointerInput(w, h) {
        // Cộng dồn từ vị trí lúc đặt tay để điểm đo không nhảy vào giữa ngón.
        var p = Offset.Zero
        detectDragGestures({ p = now }) { c, d -> c.consume(); p += d; onMove(p.unit(w, h)) }
    })
}
@Composable private fun Tag(at: Offset, w: Float, h: Float, content: @Composable () -> Unit) {
    val dp = androidx.compose.ui.platform.LocalDensity.current.density
    val y = if (at.y > 100 * dp) at.y - 44 * dp else minOf(at.y + 130 * dp, h - 34 * dp)
    Floating(CircleShape, Modifier.centered(Offset(at.x, y), w)) { Box(Modifier.padding(16.dp, 8.dp)) { content() } }
}

@Composable private fun ColorPicker(sim: SimSession, w: Float, h: Float) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var spot by remember { mutableStateOf(Offset(0.5f, 0.5f)) }
    var shot by remember { mutableStateOf<Bitmap?>(null) }
    suspend fun grab() { attempt { shot = sim.capture() } }
    LaunchedEffect(Unit) { grab() }
    // Chạm để lấy ảnh mới, kéo để dò màu trên ảnh đó.
    Canvas(Modifier.fillMaxSize().pointerInput(w, h) {
        awaitEachGesture {
            spot = awaitFirstDown().position.unit(w, h)
            scope.launch { grab() }
            while (true) { val c = awaitPointerEvent().changes.first(); spot = c.position.unit(w, h); c.consume(); if (!c.pressed) break }
        }
    }) {
        val p = Offset(spot.x * w, spot.y * h)
        drawCircle(Color.Black, 12.dp.toPx(), p, style = Stroke(5.dp.toPx()))
        drawCircle(Color.White, 12.dp.toPx(), p, style = Stroke(3.dp.toPx()))
    }
    val rgb = shot?.let { it.getPixel((spot.x * it.width).toInt().coerceAtMost(it.width - 1), (spot.y * it.height).toInt().coerceAtMost(it.height - 1)) }
    Tag(Offset(w / 2, spot.y * h), w, h) {
        Row(horizontalArrangement = Arrangement.spacedBy(10.dp), verticalAlignment = Alignment.CenterVertically) {
            if (rgb == null) Text(stringResource(R.string.reading_color)) else {
                val hex = "#%06X".format(rgb and 0xFFFFFF)
                Box(Modifier.size(26.dp).background(Color(rgb), RoundedCornerShape(6.dp)).border(1.dp, MaterialTheme.colorScheme.outline, RoundedCornerShape(6.dp)))
                Text(hex, fontFamily = FontFamily.Monospace, fontWeight = FontWeight.Bold)
                GlyphButton(R.drawable.ic_content_copy, stringResource(R.string.copy), Modifier.size(36.dp)) { context.copy(hex) }
            }
        }
    }
}

// ── Gõ chữ ──────────────────────────────────────────────────────────

/** Hai cách nhập: bật bàn phím của chính máy ảo rồi gõ trên đó, hoặc gõ bằng điện thoại rồi gửi sang. */
@Composable fun TypeBar(sim: SimSession, modifier: Modifier, onClose: () -> Unit) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val id = sim.sim.id
    var text by remember { mutableStateOf("") }
    var error by remember { mutableStateOf<String?>(null) }
    var busy by remember { mutableStateOf(false) }
    var keyboard by remember { mutableStateOf<Boolean?>(null) } // null: chưa biết
    LaunchedEffect(Unit) { attempt { keyboard = sim.host.keyboard(id) }.onFailure { error = context.explain(it) } }
    fun act(f: suspend () -> Unit) = scope.launch { busy = true; attempt { f() }.onSuccess { error = null }.onFailure { error = context.explain(it) }; busy = false }
    fun send() { if (text.isNotEmpty() && !busy) act { sim.host.type(id, text); text = "" } }

    androidx.activity.compose.BackHandler(onBack = onClose)
    Floating(RoundedCornerShape(topStart = 28.dp, topEnd = 28.dp), modifier.widthIn(max = 640.dp).fillMaxWidth()) {
        Column(Modifier.navigationBarsPadding().padding(16.dp, 8.dp, 16.dp, 12.dp), Arrangement.spacedBy(8.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text(stringResource(R.string.enter_text), Modifier.weight(1f), style = MaterialTheme.typography.titleMedium)
                GlyphButton(R.drawable.ic_close, stringResource(R.string.close), onClick = onClose)
            }
            Row(verticalAlignment = Alignment.CenterVertically) {
                Column(Modifier.weight(1f)) {
                    Text(stringResource(R.string.sim_keyboard))
                    Text(stringResource(R.string.sim_keyboard_hint), color = MaterialTheme.colorScheme.onSurfaceVariant, style = MaterialTheme.typography.bodySmall)
                }
                Switch(keyboard == true, { on ->
                    val old = keyboard
                    keyboard = on
                    act {
                        attempt { keyboard = sim.host.setKeyboard(id, on) }.onFailure { keyboard = old; throw it }
                        if (on) onClose() // nhường chỗ để gõ ngay trên máy ảo
                    }
                }, enabled = keyboard != null && !busy)
            }
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
                OutlinedTextField(text, { text = it }, Modifier.weight(1f), placeholder = { Text(stringResource(R.string.type_here)) }, maxLines = 3, shape = RoundedCornerShape(20.dp))
                FilledIconButton(::send, enabled = text.isNotEmpty() && !busy) { Glyph(R.drawable.ic_send, stringResource(R.string.send)) }
            }
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                KeyButton(R.drawable.ic_backspace, R.string.delete, Modifier.weight(1f)) { sim.key(0x2a) }
                KeyButton(R.drawable.ic_keyboard_return, R.string.return_key, Modifier.weight(1f)) { sim.key(0x28) }
            }
            error?.let { Text(it, color = MaterialTheme.colorScheme.error, style = MaterialTheme.typography.bodySmall) }
        }
    }
}
/** Phím giữ được: giữ lâu thì lặp lại. */
@Composable private fun KeyButton(icon: Int, title: Int, modifier: Modifier, onKey: () -> Unit) {
    val source = remember { MutableInteractionSource() }
    val pressed by source.collectIsPressedAsState()
    var repeated by remember { mutableStateOf(false) }
    LaunchedEffect(pressed) { if (pressed) { repeated = false; delay(450); repeated = true; while (true) { onKey(); delay(70) } } }
    OutlinedButton({ if (!repeated) onKey(); repeated = false }, modifier, interactionSource = source) {
        Glyph(icon, modifier = Modifier.padding(end = 8.dp).size(20.dp))
        Text(stringResource(title))
    }
}

// ── App và liên kết ─────────────────────────────────────────────────

@Composable fun AppsPage(host: Host, udid: String, onClose: () -> Unit) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var apps by remember { mutableStateOf<List<SimApp>?>(null) }
    var link by remember { mutableStateOf("") }
    var search by remember { mutableStateOf("") }
    var offline by remember { mutableStateOf<String?>(null) }
    var failure by remember { mutableStateOf<String?>(null) }
    LaunchedEffect(Unit) { attempt { apps = host.apps(udid) }.onFailure { offline = context.explain(it) } }
    fun act(f: suspend () -> Unit) = scope.launch { attempt { f() }.onSuccess { onClose() }.onFailure { failure = context.explain(it) } }
    fun openLink() { if (link.isNotBlank()) act { host.openUrl(udid, link.trim()) } }

    Page(stringResource(R.string.open_app), onClose) { pad ->
        LazyColumn(Modifier.fillMaxSize().padding(pad).imePadding()) {
            item {
                Column(Modifier.padding(16.dp, 8.dp), Arrangement.spacedBy(12.dp)) {
                    OutlinedTextField(link, { link = it }, Modifier.fillMaxWidth(), label = { Text(stringResource(R.string.link)) }, placeholder = { Text("https://… / myapp://…") }, singleLine = true,
                        trailingIcon = { TextButton(::openLink, enabled = link.isNotBlank()) { Text(stringResource(R.string.open)) } },
                        keyboardOptions = KeyboardOptions(KeyboardCapitalization.None, false, KeyboardType.Uri, ImeAction.Go), keyboardActions = KeyboardActions { openLink() })
                    SearchField(search, R.string.search_apps, Modifier.fillMaxWidth()) { search = it }
                    Text(stringResource(R.string.installed_apps), color = MaterialTheme.colorScheme.primary, style = MaterialTheme.typography.titleSmall)
                }
            }
            val shown = apps.orEmpty().filter { it.name.contains(search, true) || it.id.contains(search, true) }
            when {
                offline != null -> item { Text(offline!!, Modifier.padding(16.dp), MaterialTheme.colorScheme.error) }
                apps == null -> item { Box(Modifier.fillMaxWidth().padding(24.dp), Alignment.Center) { CircularProgressIndicator() } }
                shown.isEmpty() -> item { Text(stringResource(if (search.isEmpty()) R.string.no_apps else R.string.no_apps_found), Modifier.padding(16.dp), MaterialTheme.colorScheme.onSurfaceVariant) }
                else -> {
                    items(shown, { it.id }) { a ->
                        ListItem({ Text(a.name) }, Modifier.clickable { act { host.launch(udid, a.id) } }, supportingContent = if (a.name == a.id) null else ({ Text(a.id) }))
                    }
                    item { Text(stringResource(R.string.restart_hint), Modifier.padding(16.dp), MaterialTheme.colorScheme.onSurfaceVariant, style = MaterialTheme.typography.bodySmall) }
                }
            }
        }
    }
    ErrorDialog(failure) { failure = null }
}
@Composable private fun SearchField(text: String, hint: Int, modifier: Modifier, onText: (String) -> Unit) =
    OutlinedTextField(text, onText, modifier, placeholder = { Text(stringResource(hint)) }, singleLine = true, shape = CircleShape, leadingIcon = { Glyph(R.drawable.ic_search) },
        trailingIcon = if (text.isEmpty()) null else ({ GlyphButton(R.drawable.ic_close, stringResource(R.string.delete)) { onText("") } }),
        keyboardOptions = KeyboardOptions(KeyboardCapitalization.None, false, KeyboardType.Text, ImeAction.Search))

// ── Log ─────────────────────────────────────────────────────────────

private class LogLine(val id: Int, val time: String, val level: String, val source: String, val text: String) {
    val isError get() = level == "Error" || level == "Fault"
}

@Composable fun LogPage(host: Host, device: Simulator, onClose: () -> Unit) {
    val context = LocalContext.current
    var lines by remember { mutableStateOf<List<LogLine>>(emptyList()) }
    var app by remember { mutableStateOf("") }
    var search by remember { mutableStateOf("") }
    var errorsOnly by remember { mutableStateOf(false) }
    var paused by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }
    val pending = remember { ArrayList<LogLine>() }
    val list = rememberLazyListState()
    val shown = remember(lines, search, errorsOnly) { lines.filter { (!errorsOnly || it.isError) && (it.text.contains(search, true) || it.source.contains(search, true)) } }

    LaunchedEffect(Unit) {
        // Gom lại để log dồn dập không làm giật giao diện.
        launch { while (true) { delay(150); synchronized(pending) { if (pending.isNotEmpty()) { lines = (lines + pending).takeLast(2000); pending.clear() } } } }
        var n = 0
        val end = attempt {
            host.listen("/rs/logs?device=${device.id}", onText = { s ->
                val o = JSONObject(s)
                o.text("error")?.let { throw ApiError(it) }
                val name = o.text("app")
                if (name != null) app = name
                else if (!paused) synchronized(pending) { pending += LogLine(++n, o.optString("t"), o.optString("l"), o.optString("s"), o.optString("m")) }
            })
        }.exceptionOrNull()
        error = if (end is ApiError) context.explain(end) else context.getString(R.string.logs_lost)
    }
    LaunchedEffect(shown.lastOrNull()?.id) { if (!paused && shown.isNotEmpty()) list.scrollToItem(shown.lastIndex) }

    Page(app.ifEmpty { stringResource(R.string.logs) }, onClose, bottom = {
        BottomAppBar(actions = {
            FilterChip(errorsOnly, { errorsOnly = !errorsOnly }, { Text(stringResource(R.string.errors_only)) }, Modifier.padding(horizontal = 12.dp))
            GlyphButton(if (paused) R.drawable.ic_play_arrow else R.drawable.ic_pause, stringResource(if (paused) R.string.resume else R.string.pause)) { paused = !paused }
            GlyphButton(R.drawable.ic_delete, stringResource(R.string.clear_logs)) { lines = emptyList() }
            GlyphButton(R.drawable.ic_share, stringResource(R.string.share), enabled = shown.isNotEmpty()) {
                context.share(listOf(context.sharedFile("simulator-log.txt").apply { writeText(shown.joinToString("\n") { "${it.time} [${it.level}] ${it.source} ${it.text}" }) }))
            }
        })
    }) { pad ->
        Column(Modifier.fillMaxSize().padding(pad)) {
            SearchField(search, R.string.filter_logs, Modifier.fillMaxWidth().padding(16.dp, 4.dp)) { search = it }
            error?.let { Text(it, Modifier.padding(16.dp, 8.dp), MaterialTheme.colorScheme.error) }
            if (shown.isEmpty()) { if (error == null) Notice(R.drawable.ic_subject, stringResource(R.string.no_logs), stringResource(if (device.isAndroid) R.string.no_logs_android else R.string.no_logs_ios)) {} }
            else SelectionContainer {
                LazyColumn(Modifier.fillMaxSize(), list) {
                    items(shown, { it.id }) { e ->
                        Column(Modifier.padding(16.dp, 4.dp)) {
                            Text("${e.time}  ${e.level}  ${e.source}", color = if (e.isError) MaterialTheme.colorScheme.error else MaterialTheme.colorScheme.onSurfaceVariant, fontFamily = FontFamily.Monospace, fontSize = 11.sp, lineHeight = 15.sp)
                            Text(e.text, fontFamily = FontFamily.Monospace, fontSize = 11.sp, lineHeight = 15.sp)
                        }
                    }
                }
            }
        }
    }
}

// ── Báo bug ─────────────────────────────────────────────────────────

@Composable fun BugPage(host: Host, udid: String, image: Bitmap, onClose: () -> Unit) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val strokes = remember { mutableStateListOf<List<Offset>>() } // điểm tính theo tỉ lệ của ảnh
    var title by remember { mutableStateOf("") }
    var note by remember { mutableStateOf("") }
    var sending by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }
    var done by remember { mutableStateOf<Pair<BugResult, ByteArray>?>(null) }
    done?.let { (r, jpeg) -> return SavedPage(r, jpeg, stringResource(R.string.saved_on_mac), onClose) }

    fun composed(): ByteArray {
        val out = image.copy(Bitmap.Config.ARGB_8888, true)
        val c = android.graphics.Canvas(out)
        val pen = android.graphics.Paint(android.graphics.Paint.ANTI_ALIAS_FLAG).apply {
            color = 0xFFFF3B30.toInt(); style = android.graphics.Paint.Style.STROKE; strokeWidth = out.width / 80f
            strokeCap = android.graphics.Paint.Cap.ROUND; strokeJoin = android.graphics.Paint.Join.ROUND
        }
        strokes.forEach { s ->
            val path = android.graphics.Path()
            s.forEachIndexed { i, p -> if (i == 0) path.moveTo(p.x * out.width, p.y * out.height) else path.lineTo(p.x * out.width, p.y * out.height) }
            c.drawPath(path, pen)
        }
        return out.jpeg()
    }
    fun submit() = scope.launch {
        sending = true
        attempt { composed().let { done = host.reportBug(udid, title.trim(), note, it) to it } }.onFailure { error = context.explain(it) }
        sending = false
    }
    Page(stringResource(R.string.report_bug), onClose, actions = {
        if (sending) CircularProgressIndicator(Modifier.padding(16.dp).size(24.dp)) else TextButton({ submit() }, enabled = title.isNotBlank()) { Text(stringResource(R.string.save)) }
    }) { pad ->
        Column(Modifier.fillMaxSize().padding(pad).imePadding().verticalScroll(rememberScrollState()).padding(16.dp), Arrangement.spacedBy(12.dp), Alignment.CenterHorizontally) {
            OutlinedTextField(title, { title = it }, Modifier.fillMaxWidth(), label = { Text(stringResource(R.string.title)) }, singleLine = true)
            OutlinedTextField(note, { note = it }, Modifier.fillMaxWidth(), placeholder = { Text(stringResource(R.string.steps)) }, minLines = 3, maxLines = 8)
            Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                Text(stringResource(R.string.draw_hint), Modifier.weight(1f), MaterialTheme.colorScheme.onSurfaceVariant, style = MaterialTheme.typography.bodySmall)
                TextButton({ strokes.clear() }, enabled = strokes.isNotEmpty()) { Text(stringResource(R.string.clear_drawing)) }
            }
            Box(Modifier.widthIn(max = if (image.width > image.height) 480.dp else 260.dp).aspectRatio(image.width.toFloat() / image.height)) {
                Image(image.asImageBitmap(), null, Modifier.fillMaxSize(), contentScale = ContentScale.FillBounds)
                Canvas(Modifier.fillMaxSize().pointerInput(Unit) {
                    awaitEachGesture {
                        val first = awaitFirstDown().also { it.consume() }
                        val w = size.width.toFloat()
                        val h = size.height.toFloat()
                        strokes += listOf(first.position.unit(w, h))
                        while (true) {
                            val c = awaitPointerEvent().changes.first()
                            c.consume()
                            strokes[strokes.lastIndex] = strokes.last() + c.position.unit(w, h)
                            if (!c.pressed) break
                        }
                    }
                }) {
                    strokes.forEach { s ->
                        s.zipWithNext { a, b -> drawLine(MarkRed, Offset(a.x * size.width, a.y * size.height), Offset(b.x * size.width, b.y * size.height), size.width / 80, androidx.compose.ui.graphics.StrokeCap.Round) }
                    }
                }
            }
            Text(stringResource(R.string.report_hint), color = MaterialTheme.colorScheme.onSurfaceVariant, style = MaterialTheme.typography.bodySmall)
        }
    }
    ErrorDialog(error, stringResource(R.string.save_failed)) { error = null }
}
