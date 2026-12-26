package com.remotesim.app

import android.Manifest
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.SystemClock
import android.provider.Settings
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts.RequestPermission
import androidx.camera.core.CameraSelector
import androidx.camera.core.ImageAnalysis
import androidx.camera.core.ImageProxy
import androidx.camera.core.Preview
import androidx.camera.lifecycle.ProcessCameraProvider
import androidx.camera.lifecycle.awaitInstance
import androidx.camera.view.PreviewView
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.LargeTopAppBar
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.core.content.ContextCompat
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LifecycleEventEffect
import androidx.lifecycle.compose.LocalLifecycleOwner
import com.google.zxing.BarcodeFormat
import com.google.zxing.BinaryBitmap
import com.google.zxing.DecodeHintType
import com.google.zxing.LuminanceSource
import com.google.zxing.PlanarYUVLuminanceSource
import com.google.zxing.common.HybridBinarizer
import com.google.zxing.qrcode.QRCodeReader
import java.util.concurrent.Executors

private fun Context.cameraAllowed() = ContextCompat.checkSelfPermission(this, Manifest.permission.CAMERA) == PackageManager.PERMISSION_GRANTED

@Composable fun PairScreen(onClose: (() -> Unit)?, onPair: (Pairing) -> Unit) {
    val context = LocalContext.current
    var allowed by remember { mutableStateOf(context.cameraAllowed()) }
    var refused by remember { mutableStateOf(false) } // hệ thống không hỏi nữa, phải vào Cài đặt
    var missing by remember { mutableStateOf(!context.packageManager.hasSystemFeature(PackageManager.FEATURE_CAMERA_ANY)) }
    var invalid by remember { mutableStateOf(false) }
    var askedAt by remember { mutableStateOf(0L) }
    val ask = rememberLauncherForActivityResult(RequestPermission()) {
        allowed = it
        // Bị từ chối ngay tức khắc nghĩa là hệ thống không hiện bảng hỏi nữa.
        refused = !it && SystemClock.elapsedRealtime() - askedAt < 400
    }
    fun request() { askedAt = SystemClock.elapsedRealtime(); ask.launch(Manifest.permission.CAMERA) }
    fun handle(s: String) { Pairing.parse(s).let { if (it == null) invalid = true else { invalid = false; onPair(it) } } }

    if (onClose != null) BackHandler(onBack = onClose)
    LaunchedEffect(Unit) { if (!allowed && !missing) request() }
    LifecycleEventEffect(Lifecycle.Event.ON_RESUME) { allowed = context.cameraAllowed() }

    Scaffold(topBar = {
        LargeTopAppBar({ Text(stringResource(R.string.add_mac)) }, navigationIcon = { if (onClose != null) GlyphButton(R.drawable.ic_close, stringResource(R.string.close), onClick = onClose) })
    }) { pad ->
        Column(Modifier.fillMaxSize().padding(pad).verticalScroll(rememberScrollState()).padding(16.dp), Arrangement.spacedBy(20.dp), Alignment.CenterHorizontally) {
            Column(Modifier.fillMaxWidth(), Arrangement.spacedBy(12.dp)) {
                Step(1, stringResource(R.string.step_run, "remote\u2011simulator"))
                Step(2, stringResource(R.string.step_scan))
            }
            Box(Modifier.widthIn(max = 420.dp).fillMaxWidth().aspectRatio(1f).clip(RoundedCornerShape(28.dp)).background(MaterialTheme.colorScheme.surfaceContainerHigh), Alignment.Center) {
                when {
                    missing -> Text(stringResource(R.string.no_camera), Modifier.padding(32.dp), textAlign = TextAlign.Center)
                    allowed -> Scanner(onMissing = { missing = true }, onCode = ::handle)
                    else -> Column(Modifier.padding(32.dp), Arrangement.spacedBy(16.dp), Alignment.CenterHorizontally) {
                        Glyph(R.drawable.ic_photo_camera, modifier = Modifier.size(40.dp))
                        Text(stringResource(R.string.camera_needed), textAlign = TextAlign.Center)
                        Button({
                            if (refused) context.startActivity(Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.fromParts("package", context.packageName, null)))
                            else request()
                        }) { Text(stringResource(if (refused) R.string.open_settings else R.string.allow_camera)) }
                    }
                }
            }
            if (invalid) Text(stringResource(R.string.bad_code), color = MaterialTheme.colorScheme.error)
            FilledTonalButton({
                handle(context.getSystemService(ClipboardManager::class.java).primaryClip?.getItemAt(0)?.coerceToText(context)?.toString() ?: "")
            }) {
                Glyph(R.drawable.ic_content_paste, modifier = Modifier.padding(end = 8.dp).size(18.dp))
                Text(stringResource(R.string.paste_link))
            }
            TextButton({ context.openGuide() }) { Text(stringResource(R.string.how_to_use)) }
        }
    }
}

@Composable private fun Step(n: Int, text: String) = Row(horizontalArrangement = Arrangement.spacedBy(12.dp), verticalAlignment = Alignment.CenterVertically) {
    Box(Modifier.size(28.dp).background(MaterialTheme.colorScheme.primary, CircleShape), Alignment.Center) {
        Text("$n", color = MaterialTheme.colorScheme.onPrimary, style = MaterialTheme.typography.labelLarge)
    }
    Text(text)
}

@Composable private fun Scanner(onMissing: () -> Unit, onCode: (String) -> Unit) {
    val context = LocalContext.current
    val owner = LocalLifecycleOwner.current
    val view = remember { PreviewView(context).apply { implementationMode = PreviewView.ImplementationMode.COMPATIBLE } } // bản này bo góc được
    val worker = remember { Executors.newSingleThreadExecutor() }
    val found by rememberUpdatedState(onCode)
    var camera by remember { mutableStateOf<ProcessCameraProvider?>(null) }
    AndroidView({ view }, Modifier.fillMaxSize())
    LaunchedEffect(Unit) {
        attempt {
            val p = ProcessCameraProvider.awaitInstance(context)
            camera = p
            val selector = listOf(CameraSelector.DEFAULT_BACK_CAMERA, CameraSelector.DEFAULT_FRONT_CAMERA).first(p::hasCamera)
            val analysis = ImageAnalysis.Builder().setBackpressureStrategy(ImageAnalysis.STRATEGY_KEEP_ONLY_LATEST).build()
            var last = ""
            var seen = 0L
            analysis.setAnalyzer(worker) { image ->
                val text = image.use(::readQr) ?: return@setAnalyzer
                val now = System.currentTimeMillis()
                // Giữ máy trước cùng một mã thì chỉ báo một lần; đưa ra xa rồi quét lại vẫn được.
                val again = text == last && now - seen < 2000
                last = text
                seen = now
                if (!again) view.post { found(text) }
            }
            p.unbindAll()
            p.bindToLifecycle(owner, selector, Preview.Builder().build().apply { surfaceProvider = view.surfaceProvider }, analysis)
        }.onFailure { onMissing() }
    }
    DisposableEffect(Unit) { onDispose { camera?.unbindAll(); worker.shutdown() } }
}

private fun readQr(image: ImageProxy): String? {
    val plane = image.planes[0]
    val data = ByteArray(plane.buffer.remaining()).also { plane.buffer.get(it) }
    val source = PlanarYUVLuminanceSource(data, plane.rowStride, image.height, 0, 0, image.width, image.height, false)
    return qrText(source) ?: qrText(source.invert()) // Terminal nền tối có thể in mã đảo màu
}
fun qrText(source: LuminanceSource): String? = runCatching {
    QRCodeReader().decode(BinaryBitmap(HybridBinarizer(source)), mapOf(DecodeHintType.TRY_HARDER to true, DecodeHintType.POSSIBLE_FORMATS to listOf(BarcodeFormat.QR_CODE))).text
}.getOrNull()
