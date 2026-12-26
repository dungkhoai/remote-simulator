package com.remotesim.app

import androidx.compose.ui.geometry.Offset
import org.json.JSONObject
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Test
import java.util.Base64
import javax.crypto.Mac
import javax.crypto.spec.SecretKeySpec

class CoreTest {
    private val mac = Pairing("Mac", "secret", "ab", listOf("https://10.0.0.2:7443"), "https://x.trycloudflare.com", "https://ntfy.sh")
    private fun b64(s: String) = Base64.getUrlEncoder().withoutPadding().encodeToString(s.toByteArray())
    private fun link(o: JSONObject) = "remotesim://pair?d=" + b64(o.toString())

    @Test fun pairingLink() {
        assertEquals(mac, Pairing.parse(" ${link(mac.json())}\n"))
        assertNull(Pairing.parse(link(mac.copy(remote = null, mailbox = null).json()))!!.remote)
        assertNull(Pairing.parse(link(mac.copy(lan = listOf("http://10.0.0.2")).json())))
        listOf("", "https://a.b/?d=e30", "remotesim://pair", "remotesim://pair?d=%%", "remotesim://pair?d=e30").forEach { assertNull(it, Pairing.parse(it)) }
    }

    private fun letter(url: String, time: Int, token: String = "secret"): String {
        val body = b64("""{"u":"$url","t":$time}""")
        val sign = Mac.getInstance("HmacSHA256").run { init(SecretKeySpec(token.toByteArray(), "HmacSHA256")); doFinal("address.$body".toByteArray()) }.hex()
        return JSONObject().put("message", "$body.$sign").toString()
    }
    @Test fun mailboxTakesNewestSignedLetter() {
        val box = listOf(letter("https://old", 1), letter("https://new", 5), letter("https://evil", 9, "other"), "rubbish", """{"event":"open"}""")
        assertEquals("https://new", mac.newestAddress(box.joinToString("\n")))
        assertNull(mac.newestAddress(letter("http://plain", 3)))
        assertNotNull(mac.mailboxUrl())
    }

    @Test fun rotatedTouch() {
        // Góc trên trái của hình đã xoay phải về đúng góc của khung thô.
        assertEquals(Offset(0f, 1f), unrotate(Offset(0f, 0f), 90))
        assertEquals(Offset(1f, 0f), unrotate(Offset(0f, 0f), -90))
        assertEquals(Offset(1f, 1f), unrotate(Offset(0f, 0f), 180))
        assertEquals(Offset(0.2f, 0.3f), unrotate(Offset(0.2f, 0.3f), 0))
    }

    @Test fun h264Setup() {
        // 1080 × 2400, High, bốn phía bù thành bội của 16.
        val bits = StringBuilder()
        fun u(v: Int, n: Int) { bits.append(v.toString(2).padStart(n, '0')) }
        fun ue(v: Int) { val s = (v + 1).toString(2); bits.append("0".repeat(s.length - 1) + s) }
        u(100, 8); u(0, 8); u(42, 8); ue(0); ue(1); ue(0); ue(0); u(0, 1); u(0, 1); ue(0); ue(2); ue(1); u(0, 1); ue(67); ue(149); u(1, 1); u(1, 1); u(0, 1)
        while (bits.length % 8 != 0) bits.append('0')
        val sps = byteArrayOf(0x67) + bits.chunked(8).map { it.toInt(2).toByte() }
        assertEquals(1088 to 2400, spsSize(sps))
        val a = Avcc(byteArrayOf(1, 100, 0, 42, -1, -31, 0, sps.size.toByte()) + sps + byteArrayOf(1, 0, 2, 0x68, 5))
        assertEquals(4, a.lengthSize)
        assertArrayEquals(byteArrayOf(0x68, 5), a.pps.single())
        assertThrows(IllegalArgumentException::class.java) { Avcc(byteArrayOf(1, 2, 3)) }
        assertThrows(IllegalArgumentException::class.java) { Avcc(byteArrayOf(1, 100, 0, 42, -1, -31, 0, 90, 1)) }
    }
}
