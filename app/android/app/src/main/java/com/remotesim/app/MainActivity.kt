package com.remotesim.app

import android.content.Intent
import android.os.Bundle
import android.widget.Toast
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.Button
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.LargeTopAppBar
import androidx.compose.material3.ListItem
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.RadioButton
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBarDefaults
import androidx.compose.material3.pulltorefresh.PullToRefreshBox
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.input.nestedscroll.nestedScroll
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.launch

class MainActivity : ComponentActivity() {
    private var incoming by mutableStateOf<Pairing?>(null)

    override fun onCreate(state: Bundle?) {
        super.onCreate(state)
        enableEdgeToEdge()
        Appearance.load(applicationContext)
        if (state == null) handle(intent)
        val store = Macs(applicationContext)
        setContent { AppTheme { Root(store, incoming) { incoming = it } } }
    }
    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        handle(intent)
    }
    private fun handle(i: Intent) { i.dataString?.let {
        incoming = Pairing.parse(it)
        if (incoming == null) Toast.makeText(this, R.string.bad_code, Toast.LENGTH_LONG).show()
    } }
}

@Composable private fun Root(store: Macs, incoming: Pairing?, onIncoming: (Pairing?) -> Unit) {
    var macs by remember { mutableStateOf(store.all()) }
    var selected by remember { mutableStateOf(store.selected) }
    var adding by remember { mutableStateOf(false) }
    val mac = macs.firstOrNull { it.fingerprint == selected } ?: macs.firstOrNull()

    if (mac == null || adding) PairScreen(onClose = { adding = false }.takeIf { mac != null }) { onIncoming(it) }
    else key(mac.fingerprint, mac.token) {
        DevicesScreen(store, mac, macs, onSelect = { store.selected = it; selected = it }, onAdd = { adding = true }, onUnpair = { store.remove(mac); macs = store.all() })
    }
    incoming?.let { p ->
        Ask(stringResource(R.string.pair_title, p.name), stringResource(R.string.pair_message), stringResource(R.string.pair), stringResource(R.string.cancel), onDismiss = { onIncoming(null) }) {
            store.save(p)
            store.selected = p.fingerprint
            selected = p.fingerprint
            macs = store.all()
            adding = false
        }
    }
}

@Composable private fun DevicesScreen(store: Macs, mac: Pairing, macs: List<Pairing>, onSelect: (String) -> Unit, onAdd: () -> Unit, onUnpair: () -> Unit) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var host by remember { mutableStateOf<Host?>(null) }
    var sims by remember { mutableStateOf<List<Simulator>?>(null) }
    var offline by remember { mutableStateOf<String?>(null) }
    var failure by remember { mutableStateOf<String?>(null) }
    var busy by remember { mutableStateOf<Simulator?>(null) }
    var refreshing by remember { mutableStateOf(false) }
    var active by remember { mutableStateOf<Simulator?>(null) }
    var settings by remember { mutableStateOf(false) }
    var history by remember { mutableStateOf(false) }
    var menu by remember { mutableStateOf(false) }
    var confirmUnpair by remember { mutableStateOf(false) }

    suspend fun load(reconnect: Boolean) {
        attempt {
            val h = host?.takeUnless { reconnect } ?: Host.connect(store, mac)
            sims = h.simulators()
            host = h
        }.onSuccess { offline = null }.onFailure { offline = context.explain(it); sims = null }
    }
    fun act(s: Simulator, f: suspend (Host) -> Unit) {
        val h = host ?: return
        scope.launch {
            busy = s
            attempt { f(h) }.onFailure { failure = context.explain(it) }
            busy = null
        }
    }
    fun open(s: Simulator) = act(s) { it.start(s.id); active = s }
    fun shutdown(s: Simulator) = act(s) { h -> try { h.shutdown(s.id) } finally { load(false) } }

    LaunchedEffect(Unit) { load(true) }

    val live = active
    val h = host
    if (live != null && h != null) return SimulatorScreen(h, live) { active = null; scope.launch { load(false) } }

    if (settings) return SettingsPage { settings = false }
    if (history && h != null) return BugHistoryPage(h) { history = false }

    val bar = TopAppBarDefaults.exitUntilCollapsedScrollBehavior()
    Scaffold(Modifier.nestedScroll(bar.nestedScrollConnection), topBar = {
        LargeTopAppBar({ Text(mac.name, maxLines = 1) }, scrollBehavior = bar, actions = { GlyphButton(R.drawable.ic_settings, stringResource(R.string.settings)) { settings = true } }, navigationIcon = {
            Box {
                GlyphButton(R.drawable.ic_desktop_mac, stringResource(R.string.macs)) { menu = true }
                DropdownMenu(menu, { menu = false }) {
                    macs.forEach { m ->
                        DropdownMenuItem({ Text(m.name) }, { menu = false; onSelect(m.fingerprint) }, leadingIcon = { RadioButton(m.fingerprint == mac.fingerprint, null) })
                    }
                    HorizontalDivider()
                    DropdownMenuItem({ Text(stringResource(R.string.add_mac)) }, { menu = false; onAdd() }, leadingIcon = { Glyph(R.drawable.ic_add) })
                    DropdownMenuItem({ Text(stringResource(R.string.unpair)) }, { menu = false; confirmUnpair = true }, leadingIcon = { Glyph(R.drawable.ic_delete) })
                }
            }
        })
    }) { pad ->
        PullToRefreshBox(refreshing, { scope.launch { refreshing = true; load(true); refreshing = false } }, Modifier.fillMaxSize().padding(pad)) {
            val list = sims
            val historyRow: @Composable () -> Unit = {
                ListItem({ Text(stringResource(R.string.bug_history)) }, Modifier.clickable { history = true }, leadingContent = { Glyph(R.drawable.ic_history) })
            }
            LazyColumn(Modifier.fillMaxSize()) {
                when {
                    offline != null -> item {
                        Notice(R.drawable.ic_wifi_off, stringResource(R.string.cant_connect), stringResource(R.string.cant_connect_hint) + "\n\n" + offline) {
                            Button({ scope.launch { offline = null; load(true) } }) { Text(stringResource(R.string.try_again)) }
                            TextButton({ context.openGuide() }) { Text(stringResource(R.string.how_to_use)) }
                        }
                    }
                    list == null -> item { Notice(null, stringResource(R.string.connecting), null) { CircularProgressIndicator() } }
                    list.isEmpty() -> item { historyRow(); Notice(R.drawable.ic_mobile_off, stringResource(R.string.no_simulators), stringResource(R.string.no_simulators_hint)) {} }
                    else -> {
                        item {
                            val lan = host?.isLan == true
                            ListItem({ Text(stringResource(R.string.connection)) }, leadingContent = { Glyph(if (lan) R.drawable.ic_wifi else R.drawable.ic_public) },
                                trailingContent = { Text(if (lan) "Wi-Fi" else stringResource(R.string.remote), style = MaterialTheme.typography.bodyMedium) })
                            historyRow()
                        }
                        val (on, off) = list.partition { it.booted }
                        val row: @Composable (Simulator) -> Unit = { DeviceRow(it, busy, onOpen = { open(it) }, onShutdown = { shutdown(it) }) }
                        section(R.string.running, null, on, row)
                        section(null, "iPhone", off.filter { !it.isPad && !it.isAndroid }, row)
                        section(null, "iPad", off.filter { it.isPad && !it.isAndroid }, row)
                        section(null, "Android", off.filter { it.isAndroid }, row)
                    }
                }
            }
        }
    }
    if (confirmUnpair) Ask(stringResource(R.string.unpair_title, mac.name), stringResource(R.string.unpair_message), stringResource(R.string.unpair), stringResource(R.string.cancel), true, { confirmUnpair = false }, onUnpair)
    ErrorDialog(failure) { failure = null }
}

private fun LazyListScope.section(title: Int?, name: String?, list: List<Simulator>, row: @Composable (Simulator) -> Unit) {
    if (list.isEmpty()) return
    item(name ?: "running") {
        Text(name ?: stringResource(title!!), Modifier.padding(16.dp, 20.dp, 16.dp, 4.dp), MaterialTheme.colorScheme.primary, style = MaterialTheme.typography.titleSmall)
    }
    items(list, { it.id }) { row(it) }
}

@Composable private fun DeviceRow(s: Simulator, busy: Simulator?, onOpen: () -> Unit, onShutdown: () -> Unit) {
    val context = LocalContext.current
    var menu by remember { mutableStateOf(false) }
    ListItem(
        { Text(s.name) },
        Modifier.combinedClickable(enabled = busy == null, onLongClick = { menu = true }, onClick = onOpen),
        supportingContent = { Text(if (busy == s && !s.booted) stringResource(R.string.starting) else s.os) },
        leadingContent = {
            Glyph(if (s.isAndroid) R.drawable.ic_smartphone else if (s.isPad) R.drawable.ic_tablet_mac else R.drawable.ic_phone_iphone,
                tint = if (s.booted) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurfaceVariant)
        },
        trailingContent = {
            if (busy == s) CircularProgressIndicator(Modifier.padding(12.dp).size(24.dp)) else Box {
                GlyphButton(R.drawable.ic_more_vert, s.name) { menu = true }
                DropdownMenu(menu, { menu = false }) {
                    DropdownMenuItem({ Text(stringResource(R.string.open)) }, { menu = false; onOpen() }, leadingIcon = { Glyph(R.drawable.ic_play_arrow) }, enabled = busy == null)
                    DropdownMenuItem({ Text(stringResource(R.string.copy_id)) }, { menu = false; context.copy(s.id) }, leadingIcon = { Glyph(R.drawable.ic_content_copy) })
                    if (s.booted) DropdownMenuItem({ Text(stringResource(R.string.shut_down)) }, { menu = false; onShutdown() }, leadingIcon = { Glyph(R.drawable.ic_power_settings_new) }, enabled = busy == null)
                }
            }
        },
    )
}

@Composable fun Notice(icon: Int?, title: String, message: String?, action: @Composable () -> Unit) =
    Column(Modifier.fillMaxSize().padding(32.dp, 72.dp, 32.dp, 32.dp), Arrangement.spacedBy(14.dp), Alignment.CenterHorizontally) {
        if (icon != null) Glyph(icon, modifier = Modifier.size(48.dp), tint = MaterialTheme.colorScheme.onSurfaceVariant)
        Text(title, style = MaterialTheme.typography.titleLarge, textAlign = TextAlign.Center)
        if (message != null) Text(message, color = MaterialTheme.colorScheme.onSurfaceVariant, style = MaterialTheme.typography.bodyMedium, textAlign = TextAlign.Center)
        action()
    }
