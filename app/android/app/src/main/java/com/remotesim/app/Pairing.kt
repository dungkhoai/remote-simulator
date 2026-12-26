package com.remotesim.app

import android.content.Context
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import org.json.JSONArray
import org.json.JSONObject
import java.net.URI
import java.security.KeyStore
import java.security.MessageDigest
import java.util.Base64
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.Mac
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec
import javax.crypto.spec.SecretKeySpec

/** Nội dung mã QR do server in ra. Máy Mac được phân biệt bằng chứng chỉ của nó. */
data class Pairing(
    val name: String,
    val token: String,
    val fingerprint: String, // SHA-256 của chứng chỉ dùng trong mạng LAN
    val lan: List<String>,
    val remote: String?,
    val mailbox: String?, // server hộp thư, nơi máy Mac để lại địa chỉ mới
) {
    fun json() = JSONObject().put("n", name).put("t", token).put("f", fingerprint).put("l", JSONArray(lan)).putOpt("p", remote).putOpt("m", mailbox)

    private fun hmac(text: String): ByteArray =
        Mac.getInstance("HmacSHA256").run { init(SecretKeySpec(token.toByteArray(), "HmacSHA256")); doFinal(text.toByteArray()) }

    /** Nơi hỏi địa chỉ từ xa mới nhất. */
    fun mailboxUrl(): String? = mailbox?.takeIf { it.startsWith("https://") }?.let { "$it/rs-${hmac("topic").hex().take(40)}/json?poll=1&since=12h" }

    /** Đọc các thư trong hộp. Chỉ nhận thư có chữ ký đúng, vì sau đó app sẽ gửi token tới địa chỉ này. */
    fun newestAddress(letters: String): String? = letters.lineSequence().mapNotNull { line ->
        runCatching {
            val (body, sign) = JSONObject(line).getString("message").split(".").also { require(it.size == 2) }
            require(MessageDigest.isEqual(hmac("address.$body").hex().toByteArray(), sign.toByteArray()))
            JSONObject(String(base64Url(body))).let { it.getLong("t") to it.getString("u") }
        }.getOrNull()
    }.maxByOrNull { it.first }?.second?.takeIf { it.startsWith("https://") }

    companion object {
        fun parse(link: String): Pairing? = runCatching {
            val uri = URI(link.trim())
            // Mã QR chứa địa chỉ trang mở app, trang đó gọi app bằng remotesim://. Nhận cả hai.
            val page = uri.scheme == "https" && uri.host == "dungkhoai.github.io" && uri.path == "/remote-simulator/pair/"
            require(page || uri.scheme == "remotesim")
            read(JSONObject(String(base64Url((if (page) uri.rawFragment else uri.rawQuery).split("&").first { it.startsWith("d=") }.drop(2)))))
        }.getOrNull()?.takeIf { p -> (p.lan + listOfNotNull(p.remote)).all { it.startsWith("https://") } }

        fun read(o: JSONObject) = Pairing(
            o.getString("n"), o.getString("t"), o.getString("f").lowercase(), o.getJSONArray("l").strings(), o.text("p"), o.text("m"),
        )
    }
}

fun JSONObject.text(key: String): String? = if (isNull(key)) null else optString(key)
fun JSONArray.strings(): List<String> = List(length()) { getString(it) }
fun JSONArray.objects(): List<JSONObject> = List(length()) { getJSONObject(it) }
fun ByteArray.hex() = joinToString("") { "%02x".format(it) }
private fun base64Url(s: String): ByteArray = Base64.getUrlDecoder().decode(s.trimEnd('=').replace('+', '-').replace('/', '_'))

/** Danh sách máy Mac đã ghép. Token được mã hoá bằng khoá nằm trong Android Keystore. */
class Macs(context: Context) {
    private val prefs = context.getSharedPreferences("macs", Context.MODE_PRIVATE)

    private fun key(): SecretKey {
        val store = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
        (store.getKey("macs", null) as? SecretKey)?.let { return it }
        return KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore").run {
            init(
                KeyGenParameterSpec.Builder("macs", KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
                    .setBlockModes(KeyProperties.BLOCK_MODE_GCM).setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE).build()
            )
            generateKey()
        }
    }
    private fun cipher() = Cipher.getInstance("AES/GCM/NoPadding")

    @Synchronized fun all(): List<Pairing> = runCatching {
        val (iv, data) = (prefs.getString("list", null) ?: return emptyList()).split(".").map { Base64.getDecoder().decode(it) }
        val plain = cipher().run { init(Cipher.DECRYPT_MODE, key(), GCMParameterSpec(128, iv)); doFinal(data) }
        JSONArray(String(plain)).objects().map(Pairing::read)
    }.getOrDefault(emptyList()) // khoá bị mất thì phải ghép lại

    private fun write(list: List<Pairing>) {
        val c = cipher().apply { init(Cipher.ENCRYPT_MODE, key()) }
        val data = c.doFinal(JSONArray(list.map { it.json() }).toString().toByteArray())
        val b64 = Base64.getEncoder()
        prefs.edit().putString("list", b64.encodeToString(c.iv) + "." + b64.encodeToString(data)).apply()
    }
    @Synchronized fun save(p: Pairing) {
        val list = all().toMutableList()
        val i = list.indexOfFirst { it.fingerprint == p.fingerprint }
        if (i >= 0) list[i] = p else list += p
        write(list)
    }
    @Synchronized fun remove(p: Pairing) = write(all().filter { it.fingerprint != p.fingerprint })
    fun latest(p: Pairing) = all().firstOrNull { it.fingerprint == p.fingerprint } ?: p

    var selected: String
        get() = prefs.getString("selected", "")!!
        set(v) = prefs.edit().putString("selected", v).apply()
}
