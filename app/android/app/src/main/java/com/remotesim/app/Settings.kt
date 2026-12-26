package com.remotesim.app

import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.provider.Settings
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ListItem
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.RadioButton
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp

enum class Appearance(val label: Int) {
    System(R.string.appearance_system), Light(R.string.appearance_light), Dark(R.string.appearance_dark);

    companion object {
        var current by mutableStateOf(System)
            private set

        private fun prefs(c: Context) = c.getSharedPreferences("settings", Context.MODE_PRIVATE)
        fun load(c: Context) { current = entries.firstOrNull { it.name == prefs(c).getString("appearance", null) } ?: System }
        fun choose(c: Context, a: Appearance) {
            current = a
            prefs(c).edit().putString("appearance", a.name).apply()
        }
    }
}

private const val REPOSITORY = "https://github.com/dungkhoai/remote-simulator"

@Composable fun SettingsPage(onClose: () -> Unit) {
    val context = LocalContext.current
    val locale = LocalConfiguration.current.locales[0]
    val version = remember { context.packageManager.getPackageInfo(context.packageName, 0).versionName.orEmpty() }
    var choosing by remember { mutableStateOf(false) }

    Page(stringResource(R.string.settings), onClose) { pad ->
        LazyColumn(Modifier.fillMaxSize().padding(pad)) {
            item {
                Box {
                    Row(R.drawable.ic_contrast, R.string.appearance, stringResource(Appearance.current.label)) { choosing = true }
                    DropdownMenu(choosing, { choosing = false }) {
                        Appearance.entries.forEach { a ->
                            DropdownMenuItem({ Text(stringResource(a.label)) }, { choosing = false; Appearance.choose(context, a) }, leadingIcon = { RadioButton(a == Appearance.current, null) })
                        }
                    }
                }
                // Trước Android 13 app luôn theo ngôn ngữ của máy.
                if (Build.VERSION.SDK_INT >= 33) Row(R.drawable.ic_language, R.string.language, locale.getDisplayLanguage(locale).replaceFirstChar { it.titlecase(locale) }) {
                    runCatching { context.startActivity(Intent(Settings.ACTION_APP_LOCALE_SETTINGS, Uri.fromParts("package", context.packageName, null))) }
                }
                Header(R.string.help)
                Row(R.drawable.ic_help, R.string.how_to_use) { context.openGuide() }
                Row(R.drawable.ic_feedback, R.string.send_feedback) { context.openWeb("$REPOSITORY/issues") }
                Header(R.string.about)
                Row(R.drawable.ic_info, R.string.version, version, null)
                Row(R.drawable.ic_history, R.string.whats_new) { context.openWeb("$REPOSITORY/releases") }
                Row(R.drawable.ic_code, R.string.source_code) { context.openWeb(REPOSITORY) }
                Row(R.drawable.ic_subject, R.string.license, "MIT") { context.openWeb("$REPOSITORY/blob/main/LICENSE") }
            }
        }
    }
}

@Composable private fun Header(title: Int) =
    Text(stringResource(title), Modifier.padding(16.dp, 20.dp, 16.dp, 4.dp), MaterialTheme.colorScheme.primary, style = MaterialTheme.typography.titleSmall)

@Composable private fun Row(icon: Int, title: Int, value: String? = null, onClick: (() -> Unit)?) = ListItem(
    { Text(stringResource(title)) },
    if (onClick != null) Modifier.clickable(onClick = onClick) else Modifier,
    leadingContent = { Glyph(icon) },
    trailingContent = value?.let { { Text(it, style = MaterialTheme.typography.bodyMedium) } },
)
