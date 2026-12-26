package com.remotesim.app

import android.annotation.SuppressLint
import android.content.Context
import android.util.Base64
import androidx.annotation.StringRes
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.cancelChildren
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlinx.coroutines.withContext
import okhttp3.Call
import okhttp3.Callback
import okhttp3.HttpUrl

import okhttp3.HttpUrl.Companion.toHttpUrlOrNull
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.RequestBody.Companion.toRequestBody
import okhttp3.Response
import okhttp3.WebSocket
import okhttp3.WebSocketListener
import okio.ByteString
import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import java.io.IOException
import java.security.MessageDigest
import java.security.cert.CertificateException
import java.security.cert.X509Certificate
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicBoolean
import javax.net.ssl.SSLContext
import javax.net.ssl.SSLException
import javax.net.ssl.X509TrustManager
import kotlin.coroutines.resume
import kotlin.coroutines.resumeWithException

/** Lỗi có thông báo cho người dùng: câu của server, hoặc câu có sẵn trong app. */
class ApiError(val server: String? = null, @StringRes val res: Int = 0, val arg: Int = 0) : Exception(server ?: "ApiError")

fun Context.explain(e: Throwable): String = when {
    e is ApiError && e.server != null -> {
        val i = resources.getStringArray(R.array.server_keys).indexOf(e.server)
        if (i >= 0) resources.getStringArray(R.array.server_text)[i] else e.server
    }
    e is ApiError -> getString(e.res, e.arg)
    e is SSLException -> getString(R.string.error_identity)
    e is java.io.InterruptedIOException -> getString(R.string.error_timeout)
    e is IOException -> getString(R.string.error_network)
    else -> e.localizedMessage ?: e.toString()
}

data class Simulator(val id: String, val name: String, val runtime: String, val booted: Boolean, val isAndroid: Boolean) {
    val isPad get() = name.contains("iPad")
    val os: String get() {
        val p = runtime.substringAfterLast("SimRuntime.").split("-")
        return if (p.size >= 3) "${p[0]} ${p[1]}.${p[2]}" else runtime
    }
}
data class SimApp(val id: String, val name: String)
data class Stats(val cpu: Double, val memoryMB: Int)
data class BugResult(val id: String, val path: String, val markdown: String, val log: String, val regions: Int?)

/** Kết nối đã xác thực tới máy Mac. Trong LAN dùng chứng chỉ ghim theo mã QR, từ xa dùng chứng chỉ công khai. */
class Host private constructor(private val macs: Macs, @Volatile private var pairing: Pairing) {
    private data class Place(val url: HttpUrl, val lan: Boolean)
    @Volatile private lateinit var place: Place
    val isLan get() = place.lan

    companion object {
        private val json = "application/json".toMediaType()
        // Không theo chuyển hướng: token chỉ được gửi tới đúng địa chỉ đã biết.
        private val public = OkHttpClient.Builder().followRedirects(false).connectTimeout(8, TimeUnit.SECONDS).readTimeout(130, TimeUnit.SECONDS).build()

        suspend fun connect(macs: Macs, p: Pairing) = Host(macs, macs.latest(p)).apply { locate() }
    }

    private val pinned: OkHttpClient = @SuppressLint("CustomX509TrustManager") object : X509TrustManager {
        override fun checkServerTrusted(chain: Array<X509Certificate>, authType: String) {
            val got = MessageDigest.getInstance("SHA-256").digest(chain[0].encoded).hex()
            if (got != pairing.fingerprint) throw CertificateException("Unexpected certificate")
        }
        override fun checkClientTrusted(chain: Array<X509Certificate>, authType: String) = throw CertificateException()
        override fun getAcceptedIssuers() = emptyArray<X509Certificate>()
    }.let { trust ->
        val ssl = SSLContext.getInstance("TLS").apply { init(null, arrayOf(trust), null) }
        // Tên máy không cần khớp, vì đã so đúng từng byte của chứng chỉ.
        public.newBuilder().sslSocketFactory(ssl.socketFactory, trust).hostnameVerifier { _, _ -> true }.build()
    }
    private fun client(lan: Boolean) = if (lan) pinned else public

    /** Thử mọi địa chỉ cùng lúc, lấy địa chỉ trả lời trước. LAN được ưu tiên 0,7 giây. */
    suspend fun locate() = coroutineScope {
        val p = macs.latest(pairing)
        pairing = p
        val results = Channel<Result<Pair<Place, JSONObject>>>(Channel.UNLIMITED)
        val jobs = mutableListOf<suspend () -> Pair<Place, JSONObject>>()
        suspend fun ask(url: HttpUrl, lan: Boolean) = Place(url, lan).let { it to JSONObject(String(call("/rs/info", at = it, seconds = 8))) }
        p.lan.mapNotNull { it.toHttpUrlOrNull() }.forEach { jobs += { ask(it, true) } }
        p.remote?.toHttpUrlOrNull()?.let { jobs += { delay(700); ask(it, false) } }
        // Địa chỉ đã lưu có thể cũ, hỏi hộp thư song song.
        p.mailboxUrl()?.let { box ->
            jobs += {
                val letters = String(fetch(public, Request.Builder().url(box).build(), 8))
                val url = p.newestAddress(letters)?.takeIf { it != p.remote }?.toHttpUrlOrNull() ?: throw NoNews()
                ask(url, false)
            }
        }
        jobs.forEach { launch { results.send(runCatching { it() }) } }
        var last: Throwable = ApiError(res = R.string.no_address)
        repeat(jobs.size) {
            results.receive().onFailure { if (it !is NoNews) last = it }.onSuccess { (found, info) ->
                this@coroutineScope.coroutineContext.cancelChildren()
                place = found
                // Địa chỉ từ xa đổi mỗi lần server khởi động lại, nên cập nhật khi có dịp.
                val url = info.text("publicURL")
                val new = p.copy(remote = if (found.lan || url != null) url else p.remote, mailbox = info.text("mailbox") ?: p.mailbox)
                // Có thể vừa bị huỷ ghép trong lúc chờ; đừng lưu lại máy đã xoá.
                if (new != p && macs.all().any { it.fingerprint == p.fingerprint }) macs.save(new)
                pairing = new
                return@coroutineScope
            }
        }
        throw last
    }
    private class NoNews : Exception()

    // ── HTTP ────────────────────────────────────────────────────────

    private fun request(path: String, at: Place) = Request.Builder().url(at.url.resolve(path)!!).header("Authorization", "Bearer ${pairing.token}")

    private suspend fun <T> send(client: OkHttpClient, request: Request, seconds: Long, read: (Response) -> T): T = suspendCancellableCoroutine { c ->
        val call = client.newBuilder().callTimeout(seconds, TimeUnit.SECONDS).build().newCall(request)
        c.invokeOnCancellation { call.cancel() }
        call.enqueue(object : Callback {
            override fun onFailure(call: Call, e: IOException) { if (c.isActive) c.resumeWithException(e) }
            override fun onResponse(call: Call, response: Response) {
                val r = runCatching { response.use { check(it); read(it) } }
                if (c.isActive) r.fold({ c.resume(it) }, { c.resumeWithException(it) })
            }
        })
    }
    private suspend fun fetch(client: OkHttpClient, r: Request, seconds: Long) = send(client, r, seconds) { it.body!!.bytes() }
    private fun check(r: Response) {
        if (!r.isSuccessful) throw refusal(r)
    }
    private fun refusal(r: Response): ApiError {
        // Server cũ có đường dẫn cùng dạng nhưng chỉ nhận GET.
        if (r.code == 405) return ApiError(res = R.string.edit_old_server)
        val o = runCatching { JSONObject(r.body!!.string()) }.getOrNull()
        return (o?.text("message") ?: o?.text("error"))?.let { ApiError(it) } ?: ApiError(res = R.string.mac_error, arg = r.code)
    }
    private suspend fun call(path: String, body: JSONObject? = null, at: Place = place, seconds: Long = if (body == null) 30 else 120): ByteArray =
        fetch(client(at.lan), request(path, at).apply { if (body != null) post(body.toString().toRequestBody(json)) }.build(), seconds)
    private suspend fun get(path: String, seconds: Long = 30) = JSONObject(String(call(path, seconds = seconds)))
    private suspend fun post(path: String, vararg body: Pair<String, Any>) = call(path, JSONObject(mapOf(*body)))

    /** Nghe một WebSocket cho tới khi nó đóng. `onBytes`, `onText` chạy ở luồng mạng; ném lỗi trong đó sẽ đóng kết nối. */
    suspend fun listen(path: String, onOpen: (WebSocket) -> Unit = {}, onText: (String) -> Unit = {}, onBytes: (ByteString) -> Unit = {}): Unit =
        suspendCancellableCoroutine { c ->
            val done = AtomicBoolean()
            fun finish(e: Throwable?) {
                if (done.compareAndSet(false, true) && c.isActive) if (e == null) c.resume(Unit) else c.resumeWithException(e)
            }
            val at = place
            val ws = client(at.lan).newWebSocket(request(path, at).build(), object : WebSocketListener() {
                override fun onOpen(webSocket: WebSocket, response: Response) = onOpen(webSocket)
                override fun onMessage(webSocket: WebSocket, text: String) = guard(webSocket) { onText(text) }
                override fun onMessage(webSocket: WebSocket, bytes: ByteString) = guard(webSocket) { onBytes(bytes) }
                private fun guard(ws: WebSocket, f: () -> Unit) {
                    if (done.get()) return
                    try { f() } catch (e: Exception) { finish(e); ws.cancel() }
                }
                override fun onClosing(webSocket: WebSocket, code: Int, reason: String) { webSocket.close(1000, null); finish(null) }
                override fun onClosed(webSocket: WebSocket, code: Int, reason: String) = finish(null)
                override fun onFailure(webSocket: WebSocket, t: Throwable, response: Response?) = finish(if (response != null && response.code != 101) refusal(response) else t)
            })
            c.invokeOnCancellation { done.set(true); ws.cancel() }
        }

    // ── Lệnh ────────────────────────────────────────────────────────

    suspend fun simulators() = get("/grid/api").getJSONArray("devices").objects().map {
        Simulator(it.getString("device"), it.getString("name"), it.getString("runtime"), it.getString("state") == "Booted", it.text("platform") == "android")
    }
    suspend fun start(id: String) { post("/grid/api/start", "udid" to id) }
    suspend fun shutdown(id: String) { post("/grid/api/shutdown", "udid" to id) }
    suspend fun screenshot(id: String) = call("/helper/$id/screenshot")
    suspend fun startRecording(id: String) { post("/helper/$id/recording/start") }
    suspend fun stopRecording(id: String, to: File) {
        val at = place
        send(client(at.lan), request("/helper/$id/recording/stop", at).post("{}".toRequestBody(json)).build(), 600) { r ->
            to.outputStream().use { r.body!!.byteStream().copyTo(it) }
        }
    }
    suspend fun apps(id: String) = get("/rs/apps?device=$id").getJSONArray("apps").objects().map { SimApp(it.getString("bundleId"), it.getString("name")) }
    suspend fun launch(id: String, app: String) { post("/rs/launch?device=$id", "bundleId" to app) }
    suspend fun openUrl(id: String, link: String) { post("/openurl?device=$id", "url" to link) }
    suspend fun type(id: String, text: String) { post("/rs/type?device=$id", "text" to text) }
    suspend fun keyboard(id: String) = get("/rs/keyboard?device=$id").getBoolean("on")
    suspend fun setKeyboard(id: String, on: Boolean) = JSONObject(String(post("/rs/keyboard?device=$id", "on" to on))).getBoolean("on")
    suspend fun stats(id: String) = get("/rs/stats?device=$id", 8).let { Stats(it.getDouble("cpu"), it.getInt("memoryMB")) }
    suspend fun repairInput(id: String) { post("/rs/repair?device=$id") }
    suspend fun reportBug(id: String, title: String, note: String, jpeg: ByteArray, regions: List<JSONObject> = emptyList()): BugResult = withContext(Dispatchers.IO) {
        val r = post("/rs/bug?device=$id", "title" to title, "note" to note, "regions" to JSONArray(regions), "screenshot" to jpeg.base64())
        JSONObject(String(r)).let { BugResult(it.getString("id"), it.getString("path"), it.getString("markdown"), it.getString("log"), if (it.has("regions")) it.getInt("regions") else null) }
    }
    suspend fun bugs(): List<BugSummary> = try { withContext(Dispatchers.Default) { readBugs(get("/rs/bugs")) } } catch (e: ApiError) {
        throw if (e.server == "Không có đường dẫn này") ApiError(res = R.string.history_old_server) else e
    }
    suspend fun bug(id: String): BugDetail = withContext(Dispatchers.Default) { readBug(get("/rs/bugs/$id")) }
    suspend fun setBugStatus(id: String, s: BugStatus) { post("/rs/bugs/$id/status", "status" to s.code) }
    /** `title` để null khi chưa đổi: máy tính tự đổi theo ghi chú đầu nếu tiêu đề lấy từ đó. */
    suspend fun editBug(id: String, title: String?, note: String, regions: List<String>): BugDetail = withContext(Dispatchers.Default) {
        val b = JSONObject().put("note", note).put("regions", JSONArray(regions)).apply { if (title != null) put("title", title) }
        readBug(JSONObject(String(call("/rs/bugs/$id/edit", b))))
    }
    suspend fun deleteBug(id: String) { post("/rs/bugs/$id/delete") }
    suspend fun bugImage(id: String, file: String) = call("/rs/bugs/$id/$file")
}

/** Lịch sử bug. Id chỉ có chữ, số và gạch nối nhưng có thể là chữ có dấu. */
private fun JSONObject.bugSummary(regions: List<String>) = BugSummary(
    getString("id"), getString("title"), text("time"), text("simulator"), text("app"), getString("note"), regions, getBoolean("crash"), getJSONArray("images").strings(), BugStatus.entries.firstOrNull { it.code == text("status") } ?: BugStatus.Open)
fun readBugs(o: JSONObject) = o.getJSONArray("bugs").objects().map { it.bugSummary(it.getJSONArray("regions").strings()) }
fun readBug(o: JSONObject): BugDetail {
    val regions = o.getJSONArray("regions").objects().map { r ->
        val p = r.optJSONObject("place")
        BugRegionInfo(r.getString("note"), p?.let { "x ${it.getInt("x")}, y ${it.getInt("y")}, ${it.getInt("width")} × ${it.getInt("height")} ${it.getString("unit")}" }, r.text("image"))
    }
    return BugDetail(o.bugSummary(regions.map { it.note }), regions, o.getString("path"), o.getString("markdown"), o.getString("log"))
}

fun ByteArray.base64(): String = Base64.encodeToString(this, Base64.NO_WRAP)

/** Như runCatching nhưng không nuốt việc huỷ coroutine. */
inline fun <T> attempt(f: () -> T): Result<T> = try { Result.success(f()) } catch (e: CancellationException) { throw e } catch (e: Exception) { Result.failure(e) }
