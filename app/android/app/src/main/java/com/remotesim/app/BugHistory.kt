package com.remotesim.app

import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.util.LruCache
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.FilterChip
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.ListItem
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.SegmentedButton
import androidx.compose.material3.SegmentedButtonDefaults
import androidx.compose.material3.SingleChoiceSegmentedButtonRow
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.pulltorefresh.PullToRefreshBox
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import java.text.DateFormat
import java.text.SimpleDateFormat
import java.util.Locale
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

enum class BugStatus(val code: String, val label: Int, private val light: Long, private val dark: Long) {
    Open("open", R.string.status_open, 0xFFC62828, 0xFFFFB4AB),
    InProgress("in_progress", R.string.status_in_progress, 0xFF9A5B00, 0xFFFFB95C),
    Fixed("fixed", R.string.status_fixed, 0xFF1F7A3A, 0xFF7FDA96);
    val color @Composable get() = Color(if (isDark()) dark else light)
}
class BugSummary(
    val id: String, val title: String, val time: String?, val simulator: String?, app: String?,
    val note: String, val regions: List<String>, val crash: Boolean, val images: List<String>, val status: BugStatus,
) {
    val app = app.takeIf { it != "không xác định" }
}
class BugRegionInfo(val note: String, val place: String?, val image: String?)
class BugDetail(val summary: BugSummary, val regions: List<BugRegionInfo>, val path: String, val markdown: String, val log: String)

/** Báo cáo ghi bằng tiếng Việt; tên mặc định cần đổi theo ngôn ngữ của app. */
private fun Context.bugTitle(b: BugSummary) = if (b.title == "Bug chưa đặt tên") getString(R.string.untitled_bug) else b.title
fun bugTime(s: String?, date: Int = DateFormat.MEDIUM): String {
    val at = runCatching { SimpleDateFormat("HH:mm:ss dd/MM/yyyy", Locale.US).parse(s!!) }.getOrNull() ?: return s.orEmpty()
    return DateFormat.getDateTimeInstance(date, DateFormat.SHORT).format(at)
}

private val pictures = object : LruCache<String, Bitmap>(32 shl 20) {
    override fun sizeOf(key: String, value: Bitmap) = value.allocationByteCount
}
/** Ảnh nằm trên máy Mac. `small` thì thu nhỏ khi giải mã, để danh sách dài không tốn bộ nhớ. */
@Composable private fun BugImage(host: Host, id: String, file: String, modifier: Modifier, small: Boolean = false) {
    val key = "$id/$file/$small"
    var image by remember(key) { mutableStateOf(pictures.get(key)) }
    var failed by remember(key) { mutableStateOf(false) }
    LaunchedEffect(key) {
        if (image == null) attempt {
            val b = host.bugImage(id, file)
            withContext(Dispatchers.Default) {
                val o = BitmapFactory.Options()
                if (small) {
                    o.inJustDecodeBounds = true
                    BitmapFactory.decodeByteArray(b, 0, b.size, o)
                    o.inSampleSize = (maxOf(o.outWidth, o.outHeight) / 200).coerceAtLeast(1)
                    o.inJustDecodeBounds = false
                }
                BitmapFactory.decodeByteArray(b, 0, b.size, o)!!
            }
        }.onSuccess { pictures.put(key, it); image = it }.onFailure { failed = true }
    }
    Box(modifier, Alignment.Center) {
        val shown = image
        if (shown != null) Image(shown.asImageBitmap(), null, contentScale = ContentScale.Fit)
        else if (failed) Glyph(R.drawable.ic_error_outline, tint = MaterialTheme.colorScheme.onSurfaceVariant)
        else CircularProgressIndicator(Modifier.size(24.dp))
    }
}

/** Các bug đã ghi trên máy Mac này, mới nhất trước. */
@Composable fun BugHistoryPage(host: Host, onClose: () -> Unit) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val scroll = rememberLazyListState()
    var bugs by remember { mutableStateOf<List<BugSummary>?>(null) }
    var error by remember { mutableStateOf<String?>(null) }
    var refreshing by remember { mutableStateOf(false) }
    var search by remember { mutableStateOf("") }
    var filter by remember { mutableStateOf<BugStatus?>(null) }
    var opened by remember { mutableStateOf<BugSummary?>(null) }
    var deleting by remember { mutableStateOf<BugSummary?>(null) }
    var failure by remember { mutableStateOf<String?>(null) }
    // Trạng thái vừa đổi trong app, đè lên danh sách đã tải.
    val changed = remember { mutableStateMapOf<String, BugStatus>() }
    fun status(b: BugSummary) = changed[b.id] ?: b.status
    suspend fun load() { attempt { host.bugs() }.onSuccess { bugs = it; changed.clear(); error = null }.onFailure { error = context.explain(it) } }
    LaunchedEffect(Unit) { load() }
    fun removed(id: String) { bugs = bugs?.filter { it.id != id } }
    opened?.let { b ->
        return BugDetailPage(host, b, status(b), { changed[b.id] = it }, { new -> opened = new; bugs = bugs?.map { if (it.id == new.id) new else it } }, { opened = null; removed(b.id) }) { opened = null }
    }

    Page(stringResource(R.string.bug_history), onClose) { pad ->
        PullToRefreshBox(refreshing, { scope.launch { refreshing = true; load(); refreshing = false } }, Modifier.fillMaxSize().padding(pad)) {
            val all = bugs
            val shown = remember(all, search, filter, changed.toMap()) { all.orEmpty().filter { b -> (filter == null || status(b) == filter) && (listOfNotNull(context.bugTitle(b), b.app, b.simulator, b.note) + b.regions).any { it.contains(search, true) } } }
            LazyColumn(Modifier.fillMaxSize().imePadding(), scroll) {
                if (!all.isNullOrEmpty()) item {
                    SearchField(search, R.string.search_bugs, Modifier.fillMaxWidth().padding(16.dp, 8.dp)) { search = it }
                    Row(Modifier.horizontalScroll(rememberScrollState()).padding(horizontal = 16.dp), Arrangement.spacedBy(8.dp)) {
                        (listOf<BugStatus?>(null) + BugStatus.entries).forEach { s -> FilterChip(filter == s, { filter = s }, { Text(stringResource(s?.label ?: R.string.all)) }) }
                    }
                }
                when {
                    all == null && error != null -> item { LoadFailed(error) { scope.launch { error = null; load() } } }
                    all == null -> item { Box(Modifier.fillMaxWidth().padding(48.dp), Alignment.Center) { CircularProgressIndicator() } }
                    all.isEmpty() -> item { Notice(R.drawable.ic_bug_report, stringResource(R.string.no_bugs), stringResource(R.string.no_bugs_hint)) {} }
                    shown.isEmpty() -> item { Text(stringResource(R.string.no_bugs_found), Modifier.padding(16.dp), MaterialTheme.colorScheme.onSurfaceVariant) }
                    else -> items(shown, { it.id }) { b -> BugRow(host, b, status(b), { deleting = b }) { opened = b } }
                }
            }
        }
    }
    deleting?.let { b -> AskDelete({ deleting = null }) { scope.launch { attempt { host.deleteBug(b.id) }.onSuccess { removed(b.id) }.onFailure { failure = context.explain(it) } } } }
    ErrorDialog(failure) { failure = null }
}
@Composable private fun AskDelete(onDismiss: () -> Unit, onDelete: () -> Unit) =
    Ask(stringResource(R.string.delete_bug_title), stringResource(R.string.delete_bug_message), stringResource(R.string.delete), stringResource(R.string.cancel), true, onDismiss, onDelete)
/** Nút ba chấm mở danh sách thao tác. */
@Composable private fun MoreMenu(items: @Composable (close: () -> Unit) -> Unit) = Box {
    var open by remember { mutableStateOf(false) }
    GlyphButton(R.drawable.ic_more_vert, stringResource(R.string.bug_actions)) { open = true }
    DropdownMenu(open, { open = false }) { items { open = false } }
}
@Composable private fun DeleteItem(onClick: () -> Unit) {
    val red = MaterialTheme.colorScheme.error
    DropdownMenuItem({ Text(stringResource(R.string.delete_bug), color = red) }, onClick, leadingIcon = { Glyph(R.drawable.ic_delete, tint = red) })
}
@Composable private fun LoadFailed(error: String?, retry: () -> Unit) =
    Notice(R.drawable.ic_error_outline, stringResource(R.string.history_failed), error) { Button(retry) { Text(stringResource(R.string.try_again)) } }

@Composable private fun BugRow(host: Host, b: BugSummary, status: BugStatus, onDelete: () -> Unit, onOpen: () -> Unit) {
    val quiet = MaterialTheme.colorScheme.onSurfaceVariant
    ListItem(
        { Text(LocalContext.current.bugTitle(b), maxLines = 2, overflow = TextOverflow.Ellipsis) },
        Modifier.clickable(onClick = onOpen),
        supportingContent = {
            Column {
                Text(listOfNotNull(b.app, b.simulator).joinToString(" · "), maxLines = 1, overflow = TextOverflow.Ellipsis)
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    Text(stringResource(status.label), color = status.color)
                    Text(bugTime(b.time, DateFormat.SHORT), Modifier.weight(1f, false), maxLines = 1, overflow = TextOverflow.Ellipsis)
                    if (b.regions.isNotEmpty()) Text(pluralStringResource(R.plurals.areas, b.regions.size, b.regions.size))
                    if (b.crash) Text(stringResource(R.string.crashed), color = MaterialTheme.colorScheme.error)
                }
            }
        },
        leadingContent = {
            val frame = Modifier.size(56.dp).clip(RoundedCornerShape(10.dp)).background(MaterialTheme.colorScheme.surfaceContainerHighest)
            val first = b.images.firstOrNull()
            if (first != null) BugImage(host, b.id, first, frame, small = true) else Box(frame, Alignment.Center) { Glyph(R.drawable.ic_bug_report, tint = quiet) }
        },
        trailingContent = { MoreMenu { close -> DeleteItem { close(); onDelete() } } },
    )
}

@Composable private fun BugDetailPage(host: Host, b: BugSummary, status: BugStatus, onStatus: (BugStatus) -> Unit, onEdited: (BugSummary) -> Unit, onDeleted: () -> Unit, onClose: () -> Unit) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var bug by remember { mutableStateOf<BugDetail?>(null) }
    var error by remember { mutableStateOf<String?>(null) }
    var failure by remember { mutableStateOf<String?>(null) }
    var showLog by remember { mutableStateOf(false) }
    var sharing by remember { mutableStateOf(false) }
    var editing by remember { mutableStateOf(false) }
    var askDelete by remember { mutableStateOf(false) }
    var deleting by remember { mutableStateOf(false) }
    suspend fun load() { attempt { bug = host.bug(b.id) }.onSuccess { error = null }.onFailure { error = context.explain(it) } }
    LaunchedEffect(Unit) { load() }
    fun share(d: BugDetail) = scope.launch {
        sharing = true
        attempt {
            val files = buildList {
                if ("screenshot.jpg" in b.images) host.bugImage(b.id, "screenshot.jpg").let { add(context.sharedFile("${b.id}.jpg").apply { writeBytes(it) }) }
                add(context.sharedFile("${b.id}.log").apply { writeText(d.log) })
            }
            context.share(files, d.markdown)
        }.onFailure { failure = context.explain(it) }
        sharing = false
    }

    val open = bug
    if (editing && open != null) return BugEditPage(host, open, { bug = it; onEdited(it.summary); editing = false }) { editing = false }
    Page(stringResource(R.string.bug_report), onClose, actions = {
        bug?.let { d ->
            if (sharing || deleting) CircularProgressIndicator(Modifier.padding(12.dp).size(24.dp)) else {
                GlyphButton(R.drawable.ic_edit, stringResource(R.string.edit_bug)) { editing = true }
                MoreMenu { close ->
                    DropdownMenuItem({ Text(stringResource(R.string.share_report)) }, { close(); share(d) }, leadingIcon = { Glyph(R.drawable.ic_share) })
                    DeleteItem { close(); askDelete = true }
                }
            }
        }
    }) { pad ->
        val d = bug
        Column(Modifier.fillMaxSize().padding(pad).verticalScroll(rememberScrollState())) {
            if (d == null) {
                if (error != null) LoadFailed(error) { scope.launch { error = null; load() } }
                else Box(Modifier.fillMaxWidth().padding(48.dp), Alignment.Center) { CircularProgressIndicator() }
                return@Column
            }
            val picture = Modifier.fillMaxWidth().heightIn(min = 60.dp)
            SelectionContainer {
                Column(Modifier.padding(16.dp), Arrangement.spacedBy(12.dp)) {
                    Text(context.bugTitle(b), style = MaterialTheme.typography.titleLarge)
                    if (b.note.isNotEmpty()) Text(b.note)
                    // Đổi ngay trên màn hình, máy Mac không nhận thì trả lại như cũ.
                    SingleChoiceSegmentedButtonRow(Modifier.fillMaxWidth()) {
                        BugStatus.entries.forEachIndexed { i, s ->
                            SegmentedButton(status == s, {
                                if (status != s) {
                                    onStatus(s)
                                    scope.launch { attempt { host.setBugStatus(b.id, s) }.onFailure { onStatus(status); failure = context.explain(it) } }
                                }
                            }, SegmentedButtonDefaults.itemShape(i, BugStatus.entries.size)) { Text(stringResource(s.label), maxLines = 1) }
                        }
                    }
                    Fact(R.string.time, bugTime(b.time))
                    b.simulator?.let { Fact(R.string.simulator, it) }
                    b.app?.let { Fact(R.string.app, it) }
                    if (b.crash) Text(stringResource(R.string.crashed), color = MaterialTheme.colorScheme.error)
                    d.regions.forEachIndexed { i, r ->
                        HorizontalDivider()
                        Heading(stringResource(R.string.area, i + 1))
                        r.image?.let { BugImage(host, b.id, it, picture.heightIn(max = 220.dp)) }
                        if (r.note.isEmpty()) Text(stringResource(R.string.no_note), color = MaterialTheme.colorScheme.onSurfaceVariant) else Text(r.note)
                        r.place?.let { Text(it, color = MaterialTheme.colorScheme.onSurfaceVariant, style = MaterialTheme.typography.bodySmall) }
                    }
                    if ("screenshot.jpg" in b.images) {
                        HorizontalDivider()
                        Heading(stringResource(R.string.full_screen))
                        BugImage(host, b.id, "screenshot.jpg", picture.heightIn(max = 520.dp))
                    }
                    HorizontalDivider()
                    Text(d.path, color = MaterialTheme.colorScheme.onSurfaceVariant, style = MaterialTheme.typography.bodySmall)
                }
            }
            if (d.log.isNotEmpty()) {
                TextButton({ showLog = !showLog }, Modifier.padding(horizontal = 4.dp)) { Text(stringResource(if (showLog) R.string.hide_log else R.string.show_log)) }
                if (showLog) SelectionContainer { Text(d.log, Modifier.padding(16.dp, 0.dp, 16.dp, 24.dp), fontFamily = FontFamily.Monospace, fontSize = 10.sp, lineHeight = 13.sp) }
            }
        }
    }
    if (askDelete) AskDelete({ askDelete = false }) {
        scope.launch {
            deleting = true
            attempt { host.deleteBug(b.id) }.onSuccess { onDeleted() }.onFailure { failure = context.explain(it) }
            deleting = false
        }
    }
    ErrorDialog(failure) { failure = null }
}

/** Sửa tiêu đề, ghi chú chung và ghi chú của từng vùng. */
@Composable private fun BugEditPage(host: Host, d: BugDetail, onSaved: (BugDetail) -> Unit, onClose: () -> Unit) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val oldTitle = context.bugTitle(d.summary)
    var title by rememberSaveable { mutableStateOf(oldTitle) }
    var note by rememberSaveable { mutableStateOf(d.summary.note) }
    var regions by rememberSaveable { mutableStateOf(d.regions.map { it.note }) }
    var saving by remember { mutableStateOf(false) }
    var askDiscard by remember { mutableStateOf(false) }
    var failure by remember { mutableStateOf<String?>(null) }
    val changed = title != oldTitle || note != d.summary.note || regions != d.regions.map { it.note }
    fun save() = scope.launch {
        saving = true
        attempt { host.editBug(d.summary.id, title.takeIf { it != oldTitle }, note, regions) }.onSuccess(onSaved).onFailure { failure = context.explain(it) }
        saving = false
    }
    Page(stringResource(R.string.edit_bug), { if (!saving) if (changed) askDiscard = true else onClose() }, actions = {
        if (saving) CircularProgressIndicator(Modifier.padding(12.dp).size(24.dp))
        else TextButton({ save() }, enabled = changed && title.isNotBlank()) { Text(stringResource(R.string.save)) }
    }) { pad ->
        Column(Modifier.fillMaxSize().padding(pad).imePadding().verticalScroll(rememberScrollState()).padding(16.dp), Arrangement.spacedBy(12.dp)) {
            OutlinedTextField(title, { title = it }, Modifier.fillMaxWidth(), !saving, label = { Text(stringResource(R.string.title)) }, maxLines = 3)
            d.regions.forEachIndexed { i, r ->
                Heading(stringResource(R.string.area, i + 1))
                r.image?.let { BugImage(host, d.summary.id, it, Modifier.fillMaxWidth().heightIn(60.dp, 140.dp)) }
                OutlinedTextField(regions[i], { v -> regions = regions.toMutableList().also { it[i] = v } }, Modifier.fillMaxWidth(), !saving, placeholder = { Text(stringResource(R.string.whats_wrong)) }, minLines = 2, maxLines = 10)
            }
            Heading(stringResource(R.string.general_note))
            OutlinedTextField(note, { note = it }, Modifier.fillMaxWidth(), !saving, placeholder = { Text(stringResource(R.string.steps)) }, minLines = 3, maxLines = 12)
        }
    }
    if (askDiscard) Ask(stringResource(R.string.discard_edit_title), null, stringResource(R.string.discard), stringResource(R.string.keep_editing), true, { askDiscard = false }, onClose)
    ErrorDialog(failure) { failure = null }
}
@Composable private fun Heading(text: String) = Text(text, color = MaterialTheme.colorScheme.primary, style = MaterialTheme.typography.titleSmall)
@Composable private fun Fact(name: Int, value: String) = Row(horizontalArrangement = Arrangement.spacedBy(16.dp)) {
    Text(stringResource(name), Modifier.weight(0.3f), MaterialTheme.colorScheme.onSurfaceVariant)
    Text(value, Modifier.weight(0.7f))
}
