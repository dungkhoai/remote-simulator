package com.remotesim.app

import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.RectF
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.SuggestionChip
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringArrayResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.drawText
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.json.JSONObject
import java.io.ByteArrayOutputStream
import kotlin.math.roundToInt

/** Một vùng lỗi. `rect` tính theo tỉ lệ 0…1 của màn hình máy ảo. */
data class BugRegion(val id: Int, val rect: Rect, val note: String = "")

fun between(a: Offset, b: Offset) = Rect(minOf(a.x, b.x), minOf(a.y, b.y), maxOf(a.x, b.x), maxOf(a.y, b.y))
fun Offset.unit(w: Float, h: Float) = Offset((x / w).coerceIn(0f, 1f), (y / h).coerceIn(0f, 1f))

fun Bitmap.jpeg(): ByteArray = ByteArrayOutputStream().also { compress(Bitmap.CompressFormat.JPEG, 85, it) }.toByteArray()
private fun Bitmap.crop(r: Rect): Bitmap {
    val x = (r.left * width).toInt().coerceIn(0, width - 1)
    val y = (r.top * height).toInt().coerceIn(0, height - 1)
    return Bitmap.createBitmap(this, x, y, (r.width * width).roundToInt().coerceIn(1, width - x), (r.height * height).roundToInt().coerceIn(1, height - y))
}
/** Ảnh cả màn hình có viền đỏ và số thứ tự từng vùng. `k` là số pixel của một điểm trên máy ảo. */
private fun Bitmap.outlined(regions: List<BugRegion>, k: Float): Bitmap {
    val out = copy(Bitmap.Config.ARGB_8888, true)
    val c = Canvas(out)
    val red = Paint(Paint.ANTI_ALIAS_FLAG).apply { color = 0xFFFF3B30.toInt() }
    val white = Paint(Paint.ANTI_ALIAS_FLAG).apply { color = -1; textSize = 13 * k; textAlign = Paint.Align.CENTER; isFakeBoldText = true }
    regions.forEachIndexed { i, r ->
        val p = RectF(r.rect.left * width, r.rect.top * height, r.rect.right * width, r.rect.bottom * height)
        c.drawRect(p, Paint(red).apply { style = Paint.Style.STROKE; strokeWidth = 2 * k })
        // Giữ số thứ tự nằm trọn trong ảnh.
        val d = 11 * k
        val x = (p.left + d / 3).coerceIn(d, width - d)
        val y = (p.top + d / 3).coerceIn(d, height - d)
        c.drawCircle(x, y, d, red)
        c.drawText("${i + 1}", x, y - (white.ascent() + white.descent()) / 2, white)
    }
    return out
}

/** Khoanh bug: đóng băng màn hình, kéo để vẽ vùng lỗi, ghi chú từng vùng, lưu thành một báo cáo. */
@Composable fun BoxScope.MarkOverlay(host: Host, udid: String, image: Bitmap, points: Size, unitName: String, fit: Modifier, onClose: () -> Unit) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val regions = remember { mutableStateListOf<BugRegion>() }
    var drawing by remember { mutableStateOf<Rect?>(null) }
    var editing by remember { mutableStateOf<Int?>(null) }
    var saving by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }
    var done by remember { mutableStateOf<Pair<BugResult, ByteArray>?>(null) }
    var confirmDiscard by remember { mutableStateOf(false) }
    val text = rememberTextMeasurer()

    fun close() { if (saving) return; if (regions.isEmpty()) onClose() else confirmDiscard = true }
    fun save() = scope.launch {
        saving = true
        attempt {
            val (full, parts) = withContext(Dispatchers.Default) {
                image.outlined(regions, image.width / points.width).jpeg() to regions.map { r ->
                    JSONObject().put("note", r.note).put("x", (r.rect.left * points.width).toDouble()).put("y", (r.rect.top * points.height).toDouble())
                        .put("width", (r.rect.width * points.width).toDouble()).put("height", (r.rect.height * points.height).toDouble()).put("image", image.crop(r.rect).jpeg().base64())
                }
            }
            val title = regions.firstOrNull { it.note.isNotBlank() }?.note?.lines()?.first() ?: context.getString(R.string.marked_bug)
            val r = host.reportBug(udid, title, "", full, parts)
            // Server bản cũ bỏ qua các vùng mà không báo lỗi; giữ nguyên màn hình để không mất ghi chú.
            if (r.regions != parts.size) throw ApiError(res = R.string.old_server)
            done = r to full
        }.onFailure { error = context.explain(it) }
        saving = false
    }

    BackHandler { if (editing != null) editing = null else close() }
    Box(fit) {
        Image(image.asImageBitmap(), null, Modifier.fillMaxSize(), contentScale = ContentScale.FillBounds)
        Canvas(Modifier.fillMaxSize().pointerInput(points) {
            awaitEachGesture {
                val from = awaitFirstDown().position
                val w = size.width.toFloat()
                val h = size.height.toFloat()
                var moved = false
                var to = from
                while (true) {
                    val c = awaitPointerEvent().changes.first()
                    to = c.position
                    if ((to - from).getDistance() > 6.dp.toPx()) moved = true
                    if (moved && !saving) drawing = between(from.unit(w, h), to.unit(w, h))
                    c.consume()
                    if (!c.pressed) break
                }
                drawing = null
                if (saving) return@awaitEachGesture
                if (!moved) {
                    val p = from.unit(w, h)
                    editing = regions.lastOrNull { it.rect.inflate(0.01f).contains(p) }?.id
                    return@awaitEachGesture
                }
                val r = between(from.unit(w, h), to.unit(w, h))
                // Bỏ qua nét quá nhỏ do chạm nhầm.
                if (r.width * points.width >= 8 && r.height * points.height >= 8) {
                    val id = (regions.maxOfOrNull { it.id } ?: 0) + 1
                    regions += BugRegion(id, r)
                    editing = id
                }
            }
        }) {
            drawRect(Color.Black.copy(alpha = 0.12f))
            (regions.map { it.rect } + listOfNotNull(drawing)).forEachIndexed { i, r ->
                val at = Offset(r.left * size.width, r.top * size.height)
                val s = Size(r.width * size.width, r.height * size.height)
                val round = CornerRadius(4.dp.toPx())
                drawRoundRect(MarkRed.copy(alpha = 0.1f), at, s, round)
                drawRoundRect(Color.White.copy(alpha = 0.8f), at, s, round, Stroke(4.dp.toPx()))
                drawRoundRect(MarkRed, at, s, round, Stroke(2.dp.toPx()))
                if (i < regions.size) {
                    val dot = at + Offset(3.dp.toPx(), 3.dp.toPx())
                    drawCircle(MarkRed, 11.dp.toPx(), dot)
                    val t = text.measure("${i + 1}", TextStyle(Color.White, 12.sp, FontWeight.Bold))
                    drawText(t, topLeft = dot - Offset(t.size.width / 2f, t.size.height / 2f))
                }
            }
        }
    }
    val index = regions.indexOfFirst { it.id == editing }
    if (index >= 0) {
        val r = regions[index]
        NotePanel(
            Modifier.align(Alignment.BottomCenter), r, index + 1, remember(r.id) { image.crop(r.rect) },
            "${(r.rect.width * points.width).roundToInt()} × ${(r.rect.height * points.height).roundToInt()} $unitName",
            { regions[index] = r.copy(note = it) }, { editing = null; regions.removeAt(index) }, { editing = null },
        )
    } else if (drawing == null) Floating(CircleShape, Modifier.align(Alignment.BottomCenter).safeDrawingPadding().padding(12.dp)) {
        Row(Modifier.padding(6.dp), Arrangement.spacedBy(8.dp), Alignment.CenterVertically) {
            GlyphButton(R.drawable.ic_close, stringResource(R.string.cancel), enabled = !saving) { close() }
            Column(Modifier.padding(end = if (regions.isEmpty()) 18.dp else 4.dp)) {
                Text(if (regions.isEmpty()) stringResource(R.string.drag_to_mark) else pluralStringResource(R.plurals.areas, regions.size, regions.size), style = MaterialTheme.typography.titleSmall)
                if (regions.isNotEmpty()) Text(stringResource(R.string.tap_to_edit), color = MaterialTheme.colorScheme.onSurfaceVariant, style = MaterialTheme.typography.bodySmall)
            }
            if (regions.isNotEmpty()) Button({ save() }, enabled = !saving) {
                if (saving) CircularProgressIndicator(Modifier.size(20.dp), strokeWidth = 2.dp) else Text(stringResource(R.string.save))
            }
        }
    }
    done?.let { (r, full) -> SavedPage(r, full, pluralStringResource(R.plurals.saved_areas, r.regions ?: 0, r.regions ?: 0), onClose) }
    if (confirmDiscard) Ask(stringResource(R.string.discard_title), null, stringResource(R.string.discard), stringResource(R.string.keep_marking), true, { confirmDiscard = false }, onClose)
    ErrorDialog(error, stringResource(R.string.save_failed)) { error = null }
}

@Composable private fun NotePanel(modifier: Modifier, r: BugRegion, number: Int, image: Bitmap, size: String, onNote: (String) -> Unit, onDelete: () -> Unit, onDone: () -> Unit) =
    Floating(RoundedCornerShape(topStart = 28.dp, topEnd = 28.dp), modifier.widthIn(max = 640.dp).fillMaxWidth()) {
        val focus = remember { FocusRequester() }
        LaunchedEffect(r.id) { focus.requestFocus() }
        Column(Modifier.imePadding().navigationBarsPadding().padding(vertical = 8.dp)) {
            Row(Modifier.fillMaxWidth().padding(horizontal = 8.dp), verticalAlignment = Alignment.CenterVertically) {
                GlyphButton(R.drawable.ic_delete, stringResource(R.string.delete_area), tint = MaterialTheme.colorScheme.error, onClick = onDelete)
                Column(Modifier.weight(1f), horizontalAlignment = Alignment.CenterHorizontally) {
                    Text(stringResource(R.string.area, number), style = MaterialTheme.typography.titleMedium)
                    Text(size, color = MaterialTheme.colorScheme.onSurfaceVariant, style = MaterialTheme.typography.bodySmall)
                }
                TextButton(onDone) { Text(stringResource(R.string.done)) }
            }
            Row(Modifier.padding(16.dp, 4.dp), Arrangement.spacedBy(12.dp)) {
                Image(image.asImageBitmap(), null, Modifier.size(72.dp).clip(RoundedCornerShape(12.dp)).background(MaterialTheme.colorScheme.surfaceContainerLowest))
                OutlinedTextField(r.note, onNote, Modifier.weight(1f).heightIn(min = 72.dp).focusRequester(focus), placeholder = { Text(stringResource(R.string.whats_wrong)) }, maxLines = 3, shape = RoundedCornerShape(12.dp))
            }
            Row(Modifier.horizontalScroll(rememberScrollState()).padding(horizontal = 16.dp), Arrangement.spacedBy(8.dp)) {
                stringArrayResource(R.array.quick_notes).forEach { t ->
                    SuggestionChip({ onNote(if (r.note.isBlank()) t else "${r.note.trimEnd()}, ${t.replaceFirstChar(Char::lowercase)}") }, { Text(t) })
                }
            }
        }
    }

/** Kết quả sau khi lưu báo cáo. */
@Composable fun SavedPage(r: BugResult, image: ByteArray, title: String, onClose: () -> Unit) {
    val context = LocalContext.current
    Page(stringResource(R.string.bug_report), onClose, actions = { TextButton(onClose) { Text(stringResource(R.string.done)) } }) { pad ->
        Column(Modifier.fillMaxSize().padding(pad).verticalScroll(rememberScrollState()).padding(16.dp), Arrangement.spacedBy(16.dp), Alignment.CenterHorizontally) {
            Row(horizontalArrangement = Arrangement.spacedBy(10.dp), verticalAlignment = Alignment.CenterVertically) {
                Glyph(R.drawable.ic_check_circle, tint = Color(0xFF2E9E4F))
                Text(title, style = MaterialTheme.typography.titleMedium)
            }
            val shown = remember(image) { android.graphics.BitmapFactory.decodeByteArray(image, 0, image.size).asImageBitmap() }
            Image(shown, null, Modifier.heightIn(max = 360.dp).clip(RoundedCornerShape(16.dp)), contentScale = ContentScale.Fit)
            SelectionContainer { Text(r.path, color = MaterialTheme.colorScheme.onSurfaceVariant, style = MaterialTheme.typography.bodySmall) }
            Button({
                val log = context.sharedFile("${r.id}.log").apply { writeText(r.log) }
                val shot = context.sharedFile("${r.id}.jpg").apply { writeBytes(image) }
                context.share(listOf(shot, log), r.markdown)
            }) {
                Glyph(R.drawable.ic_share, modifier = Modifier.padding(end = 8.dp).size(18.dp))
                Text(stringResource(R.string.share_report))
            }
        }
    }
}
