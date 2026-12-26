package com.remotesim.app

import android.annotation.SuppressLint
import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Matrix
import android.graphics.Rect
import android.os.Build
import android.os.SystemClock
import android.view.MotionEvent
import android.view.SurfaceHolder
import android.view.SurfaceView
import androidx.activity.compose.BackHandler
import androidx.activity.compose.LocalActivity
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutVertically
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectDragGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.ListItem
import androidx.compose.material3.ListItemDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.SegmentedButton
import androidx.compose.material3.SegmentedButtonDefaults
import androidx.compose.material3.SingleChoiceSegmentedButtonRow
import androidx.compose.material3.SnackbarDuration
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.SnackbarResult
import androidx.compose.material3.Surface
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlin.math.min
import kotlin.math.roundToInt

/** Chỗ vẽ hình và nhận cảm ứng. */
@SuppressLint("ViewConstructor", "ClickableViewAccessibility")
class SimView(context: Context, private val sim: SimSession) : SurfaceView(context), SurfaceHolder.Callback {
    private enum class Mode { Idle, Waiting, One, Two, Lifting } // Waiting: chờ xem có ngón thứ hai không; Lifting: đợi nhấc hết ngón
    private var mode = Mode.Idle
    private val fingers = mutableListOf<Int>()
    private var start = Offset.Zero
    private var latest = Offset.Zero
    private var edge = 0
    private val beginSingle = Runnable {
        if (mode != Mode.Waiting) return@Runnable
        mode = Mode.One
        sim.touch("begin", start, edge)
        if (latest != start) sim.touch("move", latest, edge)
    }

    init {
        holder.addCallback(this)
        keepScreenOn = true
    }
    override fun surfaceCreated(h: SurfaceHolder) = sim.open(h.surface)
    override fun surfaceChanged(h: SurfaceHolder, format: Int, width: Int, height: Int) {}
    override fun surfaceDestroyed(h: SurfaceHolder) = sim.close()

    override fun onLayout(changed: Boolean, l: Int, t: Int, r: Int, b: Int) {
        super.onLayout(changed, l, t, r, b)
        // Vuốt từ mép là dành cho máy ảo, không phải cử chỉ Back của điện thoại.
        if (Build.VERSION.SDK_INT >= 29) systemGestureExclusionRects = listOf(Rect(0, 0, width, height))
    }

    private fun shown(e: MotionEvent, id: Int): Offset {
        val i = e.findPointerIndex(id).coerceAtLeast(0)
        return Offset((e.getX(i) / width).coerceIn(0f, 1f), (e.getY(i) / height).coerceIn(0f, 1f))
    }
    private fun point(e: MotionEvent, id: Int) = sim.raw(shown(e, id))
    /** Vuốt bắt đầu ở mép dưới là cử chỉ về màn hình chính. Mã mép tính theo khung thô: 1 trái, 2 trên, 3 dưới, 4 phải. */
    private fun homeEdge(y: Float) = if (y < 0.93f || sim.sim.isAndroid) 0 else when (sim.rotation) { 90 -> 4; -90 -> 1; 180 -> 2; else -> 3 }

    override fun onTouchEvent(e: MotionEvent): Boolean {
        val id = e.getPointerId(e.actionIndex)
        when (e.actionMasked) {
            MotionEvent.ACTION_DOWN, MotionEvent.ACTION_POINTER_DOWN -> {
                fingers += id
                if (fingers.size == 2 && mode != Mode.Two && mode != Mode.Lifting) {
                    removeCallbacks(beginSingle)
                    if (mode == Mode.One) sim.touch("end", point(e, fingers[0]), edge)
                    mode = Mode.Two
                    sim.twoFingers("begin", point(e, fingers[0]), point(e, fingers[1]))
                } else if (mode == Mode.Idle) {
                    mode = Mode.Waiting
                    start = point(e, id)
                    latest = start
                    edge = homeEdge(shown(e, id).y)
                    // Giữ ngón đầu tối đa 35 ms để biết có phải chụm hai ngón không, tránh bấm nhầm khi bắt đầu chụm.
                    postDelayed(beginSingle, 35)
                }
            }
            MotionEvent.ACTION_MOVE -> when (mode) {
                Mode.Two -> sim.twoFingers("move", point(e, fingers[0]), point(e, fingers[1]))
                Mode.One -> sim.touch("move", point(e, fingers[0]), edge)
                Mode.Waiting -> latest = point(e, fingers[0])
                else -> {}
            }
            MotionEvent.ACTION_UP, MotionEvent.ACTION_POINTER_UP -> lift(e, id)
            MotionEvent.ACTION_CANCEL -> fingers.toList().forEach { lift(e, it) }
        }
        return true
    }
    private fun lift(e: MotionEvent, id: Int) {
        if (mode == Mode.Waiting && id == fingers.firstOrNull()) { removeCallbacks(beginSingle); beginSingle.run() } // chạm rất nhanh
        if (mode == Mode.Two && id in fingers.take(2)) {
            sim.twoFingers("end", point(e, fingers[0]), point(e, fingers[1]))
            mode = Mode.Lifting
        } else if (mode == Mode.One && id == fingers.firstOrNull()) {
            sim.touch("end", point(e, id), edge)
            mode = Mode.Lifting
        }
        fingers -= id
        if (fingers.isEmpty()) mode = Mode.Idle
    }
}

fun Bitmap.turned(degrees: Int): Bitmap =
    if (degrees == 0) this else Bitmap.createBitmap(this, 0, 0, width, height, Matrix().apply { postRotate(degrees.toFloat()) }, true)

suspend fun SimSession.capture(): Bitmap {
    val data = host.screenshot(sim.id)
    return withContext(Dispatchers.Default) { BitmapFactory.decodeByteArray(data, 0, data.size)?.turned(rotation) } ?: throw ApiError(res = R.string.bad_screenshot)
}

private enum class Over { Apps, Logs, History, Type }

@Composable fun SimulatorScreen(host: Host, device: Simulator, onExit: () -> Unit) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val sim = remember { SimSession(host, device, scope) }
    val prefs = remember { context.getSharedPreferences("ui", Context.MODE_PRIVATE) }
    val snack = remember { SnackbarHostState() }
    var panel by remember { mutableStateOf(false) }
    var over by remember { mutableStateOf<Over?>(null) }
    var measure by remember { mutableStateOf<MeasureMode?>(null) }
    var marking by remember { mutableStateOf<Bitmap?>(null) }
    var bug by remember { mutableStateOf<Bitmap?>(null) }
    var showStats by remember { mutableStateOf(false) }
    var stats by remember { mutableStateOf<Stats?>(null) }
    var recordingSince by remember { mutableStateOf<Long?>(null) }
    var busy by remember { mutableStateOf(false) }
    var failure by remember { mutableStateOf<String?>(null) }
    var hideWarning by remember { mutableStateOf(false) }
    var confirmRepair by remember { mutableStateOf(false) }

    fun run(f: suspend () -> Unit) {
        scope.launch {
            busy = true
            attempt { f() }.onFailure { failure = context.explain(it) }
            busy = false
        }
    }
    suspend fun keep(name: String, message: Int, write: suspend (java.io.File) -> Unit) {
        val f = context.sharedFile(name)
        write(f)
        if (!withContext(Dispatchers.IO) { context.saveToGallery(f) }) return context.share(listOf(f))
        scope.launch {
            if (snack.showSnackbar(context.getString(message), context.getString(R.string.share), duration = SnackbarDuration.Short) == SnackbarResult.ActionPerformed) context.share(listOf(f))
        }
    }
    fun screenshot() = run {
        val shot = sim.capture()
        keep("simulator-${System.currentTimeMillis()}.png", R.string.saved_photo) { f -> withContext(Dispatchers.IO) { f.outputStream().use { shot.compress(Bitmap.CompressFormat.PNG, 100, it) } } }
    }
    fun record() = run {
        if (recordingSince == null) {
            host.startRecording(device.id)
            recordingSince = SystemClock.elapsedRealtime()
        } else {
            recordingSince = null
            keep("simulator-${System.currentTimeMillis()}.mp4", R.string.saved_video) { host.stopRecording(device.id, it) }
        }
    }

    // Tràn toàn màn hình như cầm máy thật.
    val window = LocalActivity.current?.window
    val view = LocalView.current
    DisposableEffect(window) {
        val bars = window?.let { WindowCompat.getInsetsController(it, view) }
        bars?.systemBarsBehavior = WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
        bars?.hide(WindowInsetsCompat.Type.systemBars())
        onDispose { bars?.show(WindowInsetsCompat.Type.systemBars()) }
    }
    fun use(t: Tool) {
        panel = false
        when (t) {
            Tool.Exit -> onExit()
            Tool.Keyboard -> over = Over.Type
            Tool.Screenshot -> screenshot()
            Tool.Record -> record()
            Tool.Mark -> run { marking = sim.capture() }
            Tool.Apps -> over = Over.Apps
            Tool.Logs -> over = Over.Logs
            Tool.History -> over = Over.History
            Tool.Bug -> run { bug = sim.capture() }
            Tool.Ruler -> measure = MeasureMode.Ruler
            Tool.Color -> measure = MeasureMode.Color
            Tool.Grid -> measure = MeasureMode.Grid
            Tool.Repair -> confirmRepair = true
        }
    }
    // Back của điện thoại: máy ảo Android nhận luôn, máy iOS không có nút này nên mở bảng công cụ. Không bao giờ thoát ngoài ý muốn.
    BackHandler { if (measure != null) measure = null else if (device.isAndroid) sim.button("back") else panel = true }
    LaunchedEffect(showStats) {
        while (showStats) { stats = attempt { host.stats(device.id) }.getOrNull(); delay(1500) }
    }

    BoxWithConstraints(Modifier.fillMaxSize().background(Color.Black), Alignment.Center) {
        val size = sim.displaySize
        val k = min(maxWidth.value / size.width, maxHeight.value / size.height)
        val fit = Modifier.size((size.width * k).dp, (size.height * k).dp)
        AndroidView({ SimView(it, sim) }, fit)
        if (sim.turning) Box(fit.background(Color.Black))
        val shot = marking
        measure?.let { if (shot == null) MeasureOverlay(sim, it, fit) }
        if (sim.status != SimSession.Status.Live) Floating(CircleShape) {
            Row(Modifier.padding(20.dp, 12.dp), Arrangement.spacedBy(12.dp), Alignment.CenterVertically) {
                CircularProgressIndicator(Modifier.size(22.dp), strokeWidth = 2.5.dp)
                Text(stringResource(if (sim.status == SimSession.Status.Connecting) R.string.opening else R.string.reconnecting))
            }
        }
        if (shot != null) MarkOverlay(host, device.id, shot, sim.points, sim.unitName, fit) { marking = null }
        else {
            Column(Modifier.align(Alignment.TopCenter).safeDrawingPadding().padding(12.dp), Arrangement.spacedBy(8.dp), Alignment.CenterHorizontally) {
                if (sim.inputBlocked != null && !hideWarning) Warning({ confirmRepair = true }) { hideWarning = true }
                recordingSince?.let { RecordingPill(it, ::record) }
                if (showStats) Hud(sim.fps, stats)
            }
            measure?.let { m -> MeasureBar(m, Modifier.align(Alignment.BottomCenter).safeDrawingPadding().padding(12.dp), { measure = it }) { measure = null } }
            if (over == Over.Type) TypeBar(sim, Modifier.align(Alignment.BottomCenter).imePadding()) { over = null }
            else ToolsButton(maxWidth.value, maxHeight.value, busy, prefs.getBoolean("left", false), prefs.getFloat("height", 0.62f), { l, h -> prefs.edit().putBoolean("left", l).putFloat("height", h).apply() }) { panel = true }
            // Bảng nằm cùng cửa sổ với hình nên vẫn chạm được máy ảo ở phía trên bảng.
            AnimatedVisibility(panel, Modifier.align(Alignment.BottomCenter), slideInVertically { it }, slideOutVertically { it }) {
                ToolsPanel(device, sim, recordingSince != null, showStats, { showStats = it }, (maxHeight * 0.62f).coerceAtLeast(300.dp), { panel = false }, ::use)
            }
        }
        SnackbarHost(snack, Modifier.align(Alignment.BottomCenter).safeDrawingPadding())
        when (over) {
            Over.Apps -> AppsPage(host, device.id) { over = null }
            Over.Logs -> LogPage(host, device) { over = null }
            Over.History -> BugHistoryPage(host) { over = null }
            else -> {}
        }
        bug?.let { b -> BugPage(host, device.id, b) { bug = null } }
    }

    if (confirmRepair) Ask(stringResource(R.string.fix_touch_title), stringResource(R.string.fix_touch_message), stringResource(R.string.fix), stringResource(R.string.cancel), true, { confirmRepair = false }) {
        run { host.repairInput(device.id); sim.inputBlocked = null }
    }
    ErrorDialog(failure) { failure = null }
}

// ── Phần nổi trên hình ──────────────────────────────────────────────

@Composable private fun Warning(onFix: () -> Unit, onHide: () -> Unit) = Floating(RoundedCornerShape(28.dp), Modifier.widthIn(max = 460.dp)) {
    Row(Modifier.padding(start = 18.dp, end = 4.dp), verticalAlignment = Alignment.CenterVertically) {
        Glyph(R.drawable.ic_warning, tint = Color(0xFFE88A00))
        Text(stringResource(R.string.input_warning), Modifier.weight(1f).padding(horizontal = 12.dp), style = MaterialTheme.typography.bodyMedium)
        TextButton(onFix) { Text(stringResource(R.string.fix)) }
        GlyphButton(R.drawable.ic_close, stringResource(R.string.hide), onClick = onHide)
    }
}
@Composable private fun RecordingPill(since: Long, onStop: () -> Unit) {
    var now by remember { mutableLongStateOf(SystemClock.elapsedRealtime()) }
    LaunchedEffect(since) { while (true) { now = SystemClock.elapsedRealtime(); delay(500) } }
    val s = ((now - since) / 1000).coerceAtLeast(0)
    Surface(onStop, Modifier.height(48.dp), shape = CircleShape, color = Color(0xFFD32F2F), contentColor = Color.White, shadowElevation = 6.dp) {
        Row(Modifier.padding(horizontal = 18.dp), Arrangement.spacedBy(8.dp), Alignment.CenterVertically) {
            Glyph(R.drawable.ic_stop, stringResource(R.string.stop_recording))
            Text("%d:%02d".format(s / 60, s % 60), fontWeight = FontWeight.SemiBold)
        }
    }
}
@Composable private fun Hud(fps: Int, stats: Stats?) = Floating(CircleShape) {
    Row(Modifier.padding(18.dp, 8.dp), Arrangement.spacedBy(14.dp)) {
        listOf("FPS" to "$fps", "CPU" to (stats?.let { "${it.cpu.roundToInt()}%" } ?: "–"), "RAM" to (stats?.let { "${it.memoryMB} MB" } ?: "–")).forEach { (name, value) ->
            Row(horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                Text(name, color = MaterialTheme.colorScheme.onSurfaceVariant, style = MaterialTheme.typography.labelMedium)
                Text(value, style = MaterialTheme.typography.labelMedium, fontWeight = FontWeight.Bold)
            }
        }
    }
}
@Composable private fun MeasureBar(mode: MeasureMode, modifier: Modifier, onMode: (MeasureMode) -> Unit, onClose: () -> Unit) = Floating(CircleShape, modifier) {
    Row(Modifier.padding(start = 12.dp, end = 4.dp), verticalAlignment = Alignment.CenterVertically) {
        SingleChoiceSegmentedButtonRow(Modifier.widthIn(max = 280.dp)) {
            val names = listOf(R.string.ruler_short, R.string.color_short, R.string.grid_short)
            MeasureMode.entries.forEachIndexed { i, m ->
                SegmentedButton(m == mode, { onMode(m) }, SegmentedButtonDefaults.itemShape(i, 3), icon = {}) { Text(stringResource(names[i]), maxLines = 1) }
            }
        }
        GlyphButton(R.drawable.ic_close, stringResource(R.string.close), onClick = onClose)
    }
}

/** Nút công cụ kéo được, thả ra thì bám mép trái hoặc phải. Vị trí lưu theo tỉ lệ để xoay máy không bị rơi ra ngoài. */
@Composable private fun ToolsButton(w: Float, h: Float, busy: Boolean, left0: Boolean, height0: Float, onMoved: (Boolean, Float) -> Unit, onClick: () -> Unit) {
    val density = LocalDensity.current
    var left by remember { mutableStateOf(left0) }
    var height by remember { mutableStateOf(height0) }
    var drag by remember { mutableStateOf<Offset?>(null) } // tâm nút, tính bằng dp
    val rest = Offset(if (left) 40f else w - 40f, (height * h).coerceIn(90f, maxOf(90f, h - 90f)))
    val at by rememberUpdatedState(drag ?: rest)
    val box by rememberUpdatedState(Offset(w, h))
    Box(Modifier.fillMaxSize()) {
        Floating(CircleShape, Modifier.offset { with(density) { IntOffset((at.x - 28).dp.roundToPx(), (at.y - 28).dp.roundToPx()) } }.size(56.dp).pointerInput(Unit) {
            detectDragGestures(onDragStart = { drag = at }, onDragCancel = { drag = null }, onDragEnd = {
                left = at.x < box.x / 2
                height = at.y / box.y
                drag = null
                onMoved(left, height)
            }) { c, d -> c.consume(); drag = at + d / this.density }
        }.clip(CircleShape).clickable(onClick = onClick)) {
            Box(contentAlignment = Alignment.Center) {
                if (busy) CircularProgressIndicator(Modifier.size(24.dp), strokeWidth = 2.5.dp) else Glyph(R.drawable.ic_handyman, stringResource(R.string.tools))
            }
        }
    }
}

// ── Bảng công cụ ────────────────────────────────────────────────────

private enum class Tool { Exit, Keyboard, Screenshot, Record, Mark, Apps, Logs, Bug, History, Ruler, Color, Grid, Repair }

@Composable private fun ToolsPanel(device: Simulator, sim: SimSession, recording: Boolean, showStats: Boolean, onStats: (Boolean) -> Unit, tallest: Dp, onClose: () -> Unit, pick: (Tool) -> Unit) {
    BackHandler(onBack = onClose)
    Floating(RoundedCornerShape(topStart = 28.dp, topEnd = 28.dp), Modifier.widthIn(max = 640.dp).fillMaxWidth().heightIn(max = tallest)) {
        Column {
            Row(Modifier.fillMaxWidth().padding(start = 24.dp, end = 8.dp, top = 8.dp), verticalAlignment = Alignment.CenterVertically) {
                Text(device.name, Modifier.weight(1f), style = MaterialTheme.typography.titleLarge, maxLines = 1, overflow = TextOverflow.Ellipsis)
                TextButton({ pick(Tool.Exit) }) { Text(stringResource(R.string.exit)) }
                GlyphButton(R.drawable.ic_close, stringResource(R.string.close), onClick = onClose)
            }
            Column(Modifier.verticalScroll(rememberScrollState()).padding(bottom = 16.dp)) {
            // Nút của máy: bảng vẫn mở để bấm tiếp.
            val tiles = listOfNotNull<@Composable (Modifier) -> Unit>(
                if (device.isAndroid) { m -> Tile(R.string.back, R.drawable.ic_arrow_back, m) { sim.button("back") } } else null,
                { m -> Tile(R.string.home, R.drawable.ic_home, m) { sim.button("home") } },
                { m -> Tile(R.string.recents, R.drawable.ic_filter_none, m) { sim.button("app_switcher") } },
                if (!device.isAndroid) { m -> Tile(R.string.lock, R.drawable.ic_lock, m) { sim.button("lock") } } else null,
                { m -> Tile(R.string.rotate, R.drawable.ic_screen_rotation, m) { sim.rotate() } },
                { m -> Tile(R.string.keyboard, R.drawable.ic_keyboard, m) { pick(Tool.Keyboard) } },
                { m -> Tile(R.string.screenshot, R.drawable.ic_photo_camera, m) { pick(Tool.Screenshot) } },
                { m -> Tile(if (recording) R.string.stop else R.string.record, if (recording) R.drawable.ic_stop else R.drawable.ic_fiber_manual_record, m, recording) { pick(Tool.Record) } },
                { m -> Tile(R.string.mark_bug, R.drawable.ic_crop_free, m) { pick(Tool.Mark) } },
            )
            Column(Modifier.padding(16.dp, 8.dp), Arrangement.spacedBy(12.dp)) {
                tiles.chunked(4).forEach { line -> Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) { line.forEach { it(Modifier.weight(1f)) } } }
            }
            HorizontalDivider(Modifier.padding(vertical = 4.dp))
            Line(R.string.open_app_link, R.drawable.ic_apps) { pick(Tool.Apps) }
            Line(R.string.view_logs, R.drawable.ic_subject) { pick(Tool.Logs) }
            Line(R.string.report_bug, R.drawable.ic_bug_report) { pick(Tool.Bug) }
            Line(R.string.bug_history, R.drawable.ic_history) { pick(Tool.History) }
            Text(stringResource(R.string.measure), Modifier.padding(16.dp, 14.dp, 16.dp, 2.dp), MaterialTheme.colorScheme.primary, style = MaterialTheme.typography.titleSmall)
            Line(R.string.ruler, R.drawable.ic_straighten) { pick(Tool.Ruler) }
            Line(R.string.color, R.drawable.ic_colorize) { pick(Tool.Color) }
            Line(if (device.isAndroid) R.string.grid_dp else R.string.grid_pt, R.drawable.ic_grid_on) { pick(Tool.Grid) }
            Line(R.string.stats, R.drawable.ic_speed, trailing = { Switch(showStats, null) }) { onStats(!showStats) }
            HorizontalDivider(Modifier.padding(vertical = 4.dp))
            if (device.isAndroid) Line(R.string.lock_wake, R.drawable.ic_lock) { sim.button("lock") }
            else Line(R.string.fix_touch, R.drawable.ic_touch_app, R.string.fix_touch_hint) { pick(Tool.Repair) }
            }
        }
    }
}
@Composable private fun Tile(title: Int, icon: Int, modifier: Modifier, on: Boolean = false, onClick: () -> Unit) {
    val c = MaterialTheme.colorScheme
    Column(modifier.clip(RoundedCornerShape(16.dp)).clickable(onClick = onClick), Arrangement.spacedBy(6.dp), Alignment.CenterHorizontally) {
        Box(Modifier.fillMaxWidth().height(56.dp).background(if (on) Color(0xFFD32F2F) else c.secondaryContainer, RoundedCornerShape(16.dp)), Alignment.Center) {
            Glyph(icon, tint = if (on) Color.White else c.onSecondaryContainer)
        }
        Text(stringResource(title), Modifier.padding(bottom = 4.dp), style = MaterialTheme.typography.labelMedium, maxLines = 1, overflow = TextOverflow.Ellipsis)
    }
}
@Composable private fun Line(title: Int, icon: Int, hint: Int? = null, trailing: (@Composable () -> Unit)? = null, onClick: () -> Unit) = ListItem(
    { Text(stringResource(title)) }, Modifier.clickable(onClick = onClick), supportingContent = hint?.let { { Text(stringResource(it)) } },
    leadingContent = { Glyph(icon) }, trailingContent = trailing, colors = ListItemDefaults.colors(containerColor = Color.Transparent),
)
