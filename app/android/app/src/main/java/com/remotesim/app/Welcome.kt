package com.remotesim.app

import android.content.Intent
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.requiredSize
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TopAppBar
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp

private const val INSTALL = "curl -fsSL https://raw.githubusercontent.com/dungkhoai/remote-simulator/main/install.sh | sh"

/** Trang đầu khi chưa ghép nối máy tính nào. */
@Composable fun WelcomeScreen(onScan: () -> Unit) {
    val context = LocalContext.current
    val colors = MaterialTheme.colorScheme
    var settings by remember { mutableStateOf(false) }
    if (settings) return SettingsPage { settings = false }

    Scaffold(topBar = { TopAppBar({}, actions = { GlyphButton(R.drawable.ic_settings, stringResource(R.string.settings)) { settings = true } }) }) { pad ->
        StepsPage(Modifier.padding(pad), header = {
            Box(Modifier.size(96.dp).clip(RoundedCornerShape(24.dp)).background(Brush.verticalGradient(listOf(Color(0xFF46A5FF), Color(0xFF0A52D6)))), Alignment.Center) {
                // Hình của biểu tượng app chừa lề rộng nên phóng to rồi cắt bớt.
                Glyph(R.drawable.ic_launcher_foreground, modifier = Modifier.requiredSize(144.dp), tint = Color.Unspecified)
            }
            Text("Remote Simulator", Modifier.padding(top = 20.dp), style = MaterialTheme.typography.headlineLarge, fontWeight = FontWeight.Bold, textAlign = TextAlign.Center)
            Text(stringResource(R.string.welcome_text), Modifier.padding(top = 8.dp), color = colors.onSurfaceVariant, textAlign = TextAlign.Center)
        }, steps = {
            Step(1, R.string.install_title, R.string.install_text) {
                Code(INSTALL)
                SmallButton(R.drawable.ic_share, R.string.send_command) {
                    context.startActivity(Intent.createChooser(Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, INSTALL), null))
                }
            }
            HorizontalDivider(Modifier.padding(horizontal = 16.dp))
            Step(2, R.string.run_title, R.string.run_text) { Code("remote-simulator") }
        }) {
            Button(onScan, Modifier.widthIn(max = 480.dp).fillMaxWidth()) {
                Glyph(R.drawable.ic_qr_scan, modifier = Modifier.padding(end = 10.dp).size(22.dp))
                Text(stringResource(R.string.scan), Modifier.padding(vertical = 8.dp), style = MaterialTheme.typography.titleMedium)
            }
        }
    }
}

/** Khi không nối được tới máy tính đã ghép nối. */
@Composable fun OfflinePage(reason: String, retrying: Boolean, onRetry: () -> Unit, onScan: () -> Unit, modifier: Modifier = Modifier) {
    val colors = MaterialTheme.colorScheme
    StepsPage(modifier, header = {
        Box(Modifier.size(80.dp).background(colors.errorContainer, CircleShape), Alignment.Center) {
            Glyph(R.drawable.ic_wifi_off, modifier = Modifier.size(36.dp), tint = colors.onErrorContainer)
        }
        Text(stringResource(R.string.cant_connect), Modifier.padding(top = 16.dp), style = MaterialTheme.typography.headlineMedium, fontWeight = FontWeight.Bold, textAlign = TextAlign.Center)
        Text(reason, Modifier.padding(top = 8.dp), color = colors.onSurfaceVariant, textAlign = TextAlign.Center)
    }, steps = {
        Step(1, R.string.offline_check, R.string.offline_check_text) {}
        HorizontalDivider(Modifier.padding(horizontal = 16.dp))
        Step(2, R.string.offline_run, R.string.offline_run_text) { Code("remote-simulator") }
        HorizontalDivider(Modifier.padding(horizontal = 16.dp))
        Step(3, R.string.offline_pair, R.string.offline_pair_text) { SmallButton(R.drawable.ic_qr_scan, R.string.scan, onScan) }
    }) {
        Button(onRetry, Modifier.widthIn(max = 480.dp).fillMaxWidth(), enabled = !retrying) {
            if (retrying) CircularProgressIndicator(Modifier.padding(end = 10.dp).size(20.dp), LocalContentColor.current, 2.dp)
            Text(stringResource(if (retrying) R.string.connecting else R.string.try_again), Modifier.padding(vertical = 8.dp), style = MaterialTheme.typography.titleMedium)
        }
    }
}

/** Phần đầu ở giữa, khung các bước, và một nút lớn luôn nằm dưới cùng. */
@Composable private fun StepsPage(modifier: Modifier = Modifier, header: @Composable () -> Unit, steps: @Composable () -> Unit, button: @Composable () -> Unit) {
    val context = LocalContext.current
    val colors = MaterialTheme.colorScheme
    Column(modifier.fillMaxSize()) {
        Column(Modifier.weight(1f).fillMaxWidth().verticalScroll(rememberScrollState()).padding(horizontal = 20.dp), horizontalAlignment = Alignment.CenterHorizontally) {
            Column(Modifier.widthIn(max = 480.dp).padding(bottom = 28.dp), horizontalAlignment = Alignment.CenterHorizontally) { header() }
            Surface(Modifier.widthIn(max = 520.dp).fillMaxWidth(), RoundedCornerShape(24.dp), colors.surfaceContainer) {
                Column {
                    steps()
                    HorizontalDivider(Modifier.padding(horizontal = 16.dp))
                    Row(Modifier.fillMaxWidth().clickable { context.openGuide() }.padding(16.dp), Arrangement.spacedBy(12.dp), Alignment.CenterVertically) {
                        Box(Modifier.size(28.dp), Alignment.Center) { Glyph(R.drawable.ic_help, tint = colors.primary) }
                        Text(stringResource(R.string.full_guide))
                    }
                }
            }
        }
        Box(Modifier.fillMaxWidth().padding(20.dp, 12.dp), Alignment.Center) { button() }
    }
}

@Composable private fun SmallButton(icon: Int, text: Int, onClick: () -> Unit) = FilledTonalButton(onClick) {
    Glyph(icon, modifier = Modifier.padding(end = 8.dp).size(18.dp))
    Text(stringResource(text))
}

@Composable private fun Step(n: Int, title: Int, detail: Int, more: @Composable () -> Unit) = Row(Modifier.padding(16.dp), Arrangement.spacedBy(12.dp)) {
    val colors = MaterialTheme.colorScheme
    Box(Modifier.size(28.dp).background(colors.primaryContainer, CircleShape), Alignment.Center) {
        Text("$n", color = colors.onPrimaryContainer, style = MaterialTheme.typography.labelLarge)
    }
    Column(Modifier.fillMaxWidth().padding(top = 2.dp), Arrangement.spacedBy(8.dp)) {
        Column {
            Text(stringResource(title), style = MaterialTheme.typography.titleMedium)
            Text(stringResource(detail), style = MaterialTheme.typography.bodyMedium, color = colors.onSurfaceVariant)
        }
        more()
    }
}

@Composable private fun Code(text: String) = SelectionContainer {
    Text(text, Modifier.fillMaxWidth().background(MaterialTheme.colorScheme.surfaceContainerHighest, RoundedCornerShape(10.dp)).padding(10.dp), fontFamily = FontFamily.Monospace, style = MaterialTheme.typography.bodySmall)
}
