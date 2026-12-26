package com.remotesim.app

import android.view.Surface
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.cancelChildren
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import okhttp3.WebSocket
import okio.ByteString
import okio.ByteString.Companion.toByteString
import org.json.JSONObject
import java.io.IOException
import java.util.concurrent.atomic.AtomicInteger
import kotlin.math.abs
import kotlin.math.max
import kotlin.math.min

/** Luồng hình và điều khiển của một máy ảo. Chạy khi có chỗ để vẽ, dừng khi app ra nền. */
class SimSession(val host: Host, val sim: Simulator, private val scope: CoroutineScope) {
    enum class Status { Connecting, Live, Retrying }

    var status by mutableStateOf(Status.Connecting); private set
    var pixels by mutableStateOf(Size(1206f, 2622f)); private set
    private var orientation by mutableStateOf("portrait")
    private var density by mutableStateOf<Float?>(null) // server chỉ gửi cho Android
    var fps by mutableIntStateOf(0); private set
    /** Đang đổi góc xoay: khung hình cũ không còn khớp khung hiển thị mới. */
    var turning by mutableStateOf(false); private set
    var inputBlocked by mutableStateOf<String?>(null)

    private var surface: Surface? = null
    private var video: Job? = null
    private var others: List<Job> = emptyList()
    @Volatile private var decoder: Decoder? = null
    @Volatile private var control: WebSocket? = null
    private val frames = AtomicInteger()
    private var lastSize = 0
    private var ack = 0

    fun open(s: Surface) {
        close()
        surface = s
        startVideo()
        others = listOf(
            scope.launch { runControl() },
            scope.launch { while (true) { delay(1000); fps = frames.getAndSet(0) } },
        )
    }
    /** Sau khi hàm này trả về, không còn gì vẽ ra `surface` nữa. */
    fun close() {
        surface = null
        stopVideo()
        others.forEach { it.cancel() }
        others = emptyList()
        control = null
    }
    private fun startVideo() {
        val s = surface ?: return
        stopVideo()
        video = scope.launch { runVideo(s) }
    }
    private fun stopVideo() {
        video?.cancel()
        video = null
        decoder?.release()
        decoder = null
    }

    // ── Hình ────────────────────────────────────────────────────────

    private suspend fun runVideo(s: Surface) {
        var failures = 0
        while (true) {
            attempt {
                host.start(sim.id) // cũng dựng lại phiên nếu server vừa khởi động lại
                val d = Decoder(s, (rotation + 360) % 360) { failures = 0; if (turning) turning = false; if (status != Status.Live) status = Status.Live }
                decoder = d
                try {
                    coroutineScope {
                        // Màn hình tĩnh vẫn có gói đều đặn; im lặng 8 giây là đã mất kết nối.
                        var last = System.nanoTime()
                        val watchdog = launch { while (isActive) { delay(2000); if (System.nanoTime() - last > 8_000_000_000) throw IOException("silent") } }
                        host.listen("/helper/${sim.id}/stream.avcc", onBytes = { last = System.nanoTime(); consume(d, it) })
                        watchdog.cancel()
                    }
                } finally {
                    withContext(kotlinx.coroutines.NonCancellable + Dispatchers.Default) { d.release() }
                }
            }
            status = Status.Retrying
            delay(1000)
            // Có thể vừa ra khỏi nhà hoặc server đã đổi địa chỉ.
            if (++failures % 3 == 0) attempt { host.locate() }
        }
    }

    /** Mỗi gói: [độ dài u32 BE][tag][dữ liệu], độ dài gồm cả tag. */
    private fun consume(d: Decoder, b: ByteString) {
        var i = 0
        while (b.size - i >= 5) {
            val n = (0..3).fold(0) { v, k -> v shl 8 or (b[i + k].toInt() and 0xff) }
            if (n < 1 || b.size - i - 4 < n) return
            val tag = b[i + 4].toInt()
            if (tag in 1..3) {
                val payload = b.substring(i + 5, i + 4 + n).toByteArray()
                if (tag == 1) d.configure(payload) else if (payload.isNotEmpty()) {
                    d.feed(payload, tag == 2)
                    // Màn hình đứng yên thì server vẫn gửi lại khung cũ, có cỡ gần như y hệt khung trước. Chỉ đếm khung có thay đổi.
                    if (payload.size > 1000 && abs(payload.size - lastSize) > 32) frames.incrementAndGet()
                    lastSize = payload.size
                }
            }
            i += 4 + n
        }
    }

    // ── Điều khiển ──────────────────────────────────────────────────

    private suspend fun runControl() {
        while (true) {
            attempt {
                host.listen("/helper/${sim.id}/ws", onOpen = {
                    control = it
                    // Lần nhập đầu tiên bắt server kiểm tra trạng thái cảm ứng, khá lâu, khiến cú vuốt đầu bị dồn thành một chạm.
                    // Nhả phím Cmd (vô hại) để việc kiểm tra xong trước khi người dùng chạm.
                    send(6, true, "type" to "up", "usage" to 0xe3)
                }, onBytes = { b -> if (b.size > 1) scope.launch { receive(b[0].toInt() and 0xff, b.substring(1).utf8()) } })
            }
            control = null
            delay(1000)
        }
    }
    private fun receive(tag: Int, body: String) {
        val o = runCatching { JSONObject(body) }.getOrNull() ?: return
        if (tag == 0x82 && o.optDouble("width") > 0 && o.optDouble("height") > 0) {
            val before = rotation
            pixels = Size(o.getDouble("width").toFloat(), o.getDouble("height").toFloat())
            orientation = o.getString("orientation")
            density = o.optDouble("scale").takeIf { it > 0 }?.toFloat()
            // Góc xoay là của bộ giải mã, đổi góc phải mở lại luồng hình.
            if (rotation != before && video != null) { turning = true; startVideo() }
        } else if (tag == 0x84) {
            if (o.optBoolean("ok")) inputBlocked = null else o.text("error")?.let { inputBlocked = it }
        }
    }
    @Synchronized private fun send(tag: Int, confirm: Boolean, vararg body: Pair<String, Any>) {
        val o = JSONObject(mapOf(*body))
        if (confirm) o.put("ack", ++ack)
        control?.send((byteArrayOf(tag.toByte()) + o.toString().toByteArray()).toByteString())
    }
    fun touch(type: String, p: Offset, edge: Int) {
        val at = arrayOf<Pair<String, Any>>("type" to type, "x" to p.x.toDouble(), "y" to p.y.toDouble())
        send(3, type == "begin", *if (edge == 0) at else at + ("edge" to edge))
    }
    fun twoFingers(type: String, a: Offset, b: Offset) =
        send(5, false, "type" to type, "x1" to a.x.toDouble(), "y1" to a.y.toDouble(), "x2" to b.x.toDouble(), "y2" to b.y.toDouble())
    fun button(name: String) = send(4, true, "button" to name)
    fun key(usage: Int) {
        send(6, false, "type" to "down", "usage" to usage)
        send(6, false, "type" to "up", "usage" to usage)
    }
    fun rotate() {
        val order = listOf("portrait", "landscape_right", "portrait_upside_down", "landscape_left")
        var to = order[(order.indexOf(orientation) + 1) % 4]
        if (!isPad && to == "portrait_upside_down") to = "landscape_left" // iPhone không có tư thế lộn ngược
        send(7, false, "orientation" to to)
    }

    // ── Hình học ────────────────────────────────────────────────────

    /** Khung hình thô luôn theo chiều dọc của máy iOS; khi máy nằm ngang thì xoay lúc hiển thị. Tính theo chiều kim đồng hồ. */
    val rotation: Int get() {
        val rawLandscape = pixels.width > pixels.height
        return when (orientation) {
            "landscape_left" -> if (rawLandscape) 0 else 90
            "landscape_right" -> if (rawLandscape) 0 else -90
            "portrait_upside_down" -> 180
            else -> 0
        }
    }
    val displaySize: Size get() = if (abs(rotation) == 90) Size(pixels.height, pixels.width) else pixels
    val unitName get() = if (density == null) "pt" else "dp"
    /** Số pixel trên một point (iOS) hoặc dp (Android) của máy ảo. */
    private val scale: Float get() = density ?: if (min(pixels.width, pixels.height) > 1000 && !isPad) 3f else 2f
    val points: Size get() = displaySize / scale
    private val isPad get() = max(pixels.width, pixels.height) / min(pixels.width, pixels.height) < 1.6f

    /** Điểm trên hình đang hiển thị (0…1) đổi sang khung thô của máy ảo. */
    fun raw(p: Offset) = unrotate(p, rotation)
}

fun unrotate(p: Offset, rotation: Int) = when (rotation) {
    90 -> Offset(p.y, 1 - p.x)
    -90 -> Offset(1 - p.y, p.x)
    180 -> Offset(1 - p.x, 1 - p.y)
    else -> p
}
