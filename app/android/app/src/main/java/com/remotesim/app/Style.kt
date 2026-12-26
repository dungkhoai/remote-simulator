package com.remotesim.app

import android.widget.Toast
import android.content.ClipData
import android.content.ClipboardManager
import android.content.ContentValues
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.provider.MediaStore
import androidx.activity.ComponentActivity
import androidx.activity.SystemBarStyle
import androidx.activity.compose.BackHandler
import androidx.activity.enableEdgeToEdge
import androidx.annotation.DrawableRes
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.RowScope
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.dynamicDarkColorScheme
import androidx.compose.material3.dynamicLightColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.core.content.FileProvider
import java.io.File

val MarkRed = Color(0xFFFF3B30)

@Composable fun isDark() = when (Appearance.current) { Appearance.System -> isSystemInDarkTheme(); Appearance.Light -> false; Appearance.Dark -> true }

@Composable fun AppTheme(content: @Composable () -> Unit) {
    val dark = isDark()
    val context = LocalContext.current
    // Biểu tượng trên thanh trạng thái phải theo nền của app, không theo hệ thống.
    LaunchedEffect(dark) {
        val style = if (dark) SystemBarStyle.dark(0) else SystemBarStyle.light(0, 0)
        (context as? ComponentActivity)?.enableEdgeToEdge(style, style)
    }
    val colors = when {
        Build.VERSION.SDK_INT >= 31 -> if (dark) dynamicDarkColorScheme(context) else dynamicLightColorScheme(context)
        // Trước Android 12 không có màu theo hình nền: dùng xanh dương của app với nền xám trung tính.
        dark -> darkColorScheme(
            primary = Color(0xFFABC7FF), onPrimary = Color(0xFF002F66), primaryContainer = Color(0xFF004590), onPrimaryContainer = Color(0xFFD7E3FF),
            secondaryContainer = Color(0xFF3B4664), onSecondaryContainer = Color(0xFFD9E2FF),
            background = Color(0xFF111318), surface = Color(0xFF111318), surfaceContainerLowest = Color(0xFF0C0E13), surfaceContainerLow = Color(0xFF191C20),
            surfaceContainer = Color(0xFF1D2024), surfaceContainerHigh = Color(0xFF282A2F), surfaceContainerHighest = Color(0xFF33353A), surfaceVariant = Color(0xFF44474E),
        )
        else -> lightColorScheme(
            primary = Color(0xFF0B5CD6), primaryContainer = Color(0xFFD7E3FF), onPrimaryContainer = Color(0xFF001B3F),
            secondaryContainer = Color(0xFFDCE4F9), onSecondaryContainer = Color(0xFF151B2C),
            background = Color(0xFFF9F9FC), surface = Color(0xFFF9F9FC), surfaceContainerLowest = Color.White, surfaceContainerLow = Color(0xFFF3F4F8),
            surfaceContainer = Color(0xFFEDEEF3), surfaceContainerHigh = Color(0xFFE8E9EE), surfaceContainerHighest = Color(0xFFE2E3E8), surfaceVariant = Color(0xFFE0E2EC),
        )
    }
    MaterialTheme(colors, content = content)
}

@Composable fun Glyph(@DrawableRes id: Int, label: String? = null, modifier: Modifier = Modifier, tint: Color = LocalContentColor.current) =
    Icon(painterResource(id), label, modifier, tint)

@Composable fun GlyphButton(@DrawableRes id: Int, label: String, modifier: Modifier = Modifier, enabled: Boolean = true, tint: Color = LocalContentColor.current, onClick: () -> Unit) =
    IconButton(onClick, modifier, enabled) { Glyph(id, label, tint = if (enabled) tint else LocalContentColor.current) }

/** Nền cho các nút và nhãn nổi trên hình máy ảo. */
@Composable fun Floating(shape: Shape, modifier: Modifier = Modifier, content: @Composable () -> Unit) =
    Surface(modifier, shape, MaterialTheme.colorScheme.surfaceContainerHigh, shadowElevation = 6.dp, content = content)

@Composable fun Ask(title: String, message: String?, confirm: String, dismiss: String?, danger: Boolean = false, onDismiss: () -> Unit, onConfirm: () -> Unit) = AlertDialog(
    onDismissRequest = onDismiss,
    title = { Text(title) },
    text = message?.let { { Text(it) } },
    confirmButton = { TextButton({ onDismiss(); onConfirm() }) { Text(confirm, color = if (danger) MaterialTheme.colorScheme.error else Color.Unspecified) } },
    dismissButton = dismiss?.let { { TextButton(onDismiss) { Text(it) } } },
)
@Composable fun ErrorDialog(message: String?, title: String = stringResource(R.string.failed), onDismiss: () -> Unit) {
    if (message != null) Ask(title, message, stringResource(R.string.ok), null, onDismiss = onDismiss) {}
}

/** Trang phủ kín màn hình, đóng bằng nút hoặc cử chỉ Back. */
@Composable fun Page(title: String, onClose: () -> Unit, actions: @Composable RowScope.() -> Unit = {}, bottom: @Composable () -> Unit = {}, content: @Composable (PaddingValues) -> Unit) {
    BackHandler(onBack = onClose)
    Scaffold(
        topBar = { TopAppBar({ Text(title, maxLines = 1) }, navigationIcon = { GlyphButton(R.drawable.ic_close, stringResource(R.string.close), onClick = onClose) }, actions = actions) },
        bottomBar = bottom, content = content,
    )
}

/** Máy không có trình duyệt thì chép địa chỉ. */
fun Context.openGuide() = openWeb(getString(R.string.guide_url))
fun Context.openWeb(url: String) {
    runCatching { startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(url))) }.onFailure {
        copy(url)
        Toast.makeText(this, R.string.copied, Toast.LENGTH_SHORT).show()
    }
}
fun Context.copy(text: String) = getSystemService(ClipboardManager::class.java).setPrimaryClip(ClipData.newPlainText("Remote Sim", text))

/** Tệp tạm để chia sẻ, dọn bớt tệp của những lần trước. */
fun Context.sharedFile(name: String): File {
    val dir = File(cacheDir, "shared").apply { mkdirs() }
    dir.listFiles()?.filter { it.lastModified() < System.currentTimeMillis() - 86_400_000 }?.forEach { it.delete() }
    return File(dir, name)
}
fun Context.share(files: List<File>, text: String? = null) {
    val uris = ArrayList(files.map { FileProvider.getUriForFile(this, "$packageName.files", it) })
    val i = Intent(if (uris.size == 1) Intent.ACTION_SEND else Intent.ACTION_SEND_MULTIPLE)
    i.type = if (uris.size == 1) mime(files[0]) else "*/*"
    if (uris.size == 1) i.putExtra(Intent.EXTRA_STREAM, uris[0]) else i.putParcelableArrayListExtra(Intent.EXTRA_STREAM, uris)
    if (text != null) i.putExtra(Intent.EXTRA_TEXT, text)
    i.clipData = ClipData.newRawUri(null, uris[0]).apply { uris.drop(1).forEach { addItem(ClipData.Item(it)) } }
    i.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
    startActivity(Intent.createChooser(i, null))
}
private fun mime(f: File) = when (f.extension) { "jpg" -> "image/jpeg"; "png" -> "image/png"; "mp4" -> "video/mp4"; else -> "text/plain" }

/** Lưu vào thư viện ảnh. Trước Android 10 cần thêm quyền nên trả về false để app mở bảng chia sẻ. */
fun Context.saveToGallery(f: File): Boolean {
    if (Build.VERSION.SDK_INT < 29) return false
    val video = f.extension == "mp4"
    val v = ContentValues().apply {
        put(MediaStore.MediaColumns.DISPLAY_NAME, f.name)
        put(MediaStore.MediaColumns.MIME_TYPE, mime(f))
        put(MediaStore.MediaColumns.RELATIVE_PATH, if (video) "Movies/Remote Sim" else "Pictures/Remote Sim")
        put(MediaStore.MediaColumns.IS_PENDING, 1)
    }
    val to: Uri = contentResolver.insert(if (video) MediaStore.Video.Media.EXTERNAL_CONTENT_URI else MediaStore.Images.Media.EXTERNAL_CONTENT_URI, v) ?: return false
    return runCatching {
        contentResolver.openOutputStream(to)!!.use { out -> f.inputStream().use { it.copyTo(out) } }
        contentResolver.update(to, ContentValues().apply { put(MediaStore.MediaColumns.IS_PENDING, 0) }, null, null)
    }.onFailure { contentResolver.delete(to, null, null) }.isSuccess
}
