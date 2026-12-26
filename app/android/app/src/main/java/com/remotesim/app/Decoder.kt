package com.remotesim.app

import android.media.MediaCodec
import android.media.MediaCodecInfo.CodecCapabilities.FEATURE_LowLatency
import android.media.MediaFormat
import android.os.Build
import android.os.Handler
import android.os.HandlerThread
import android.view.Surface
import java.io.IOException
import java.nio.ByteBuffer
import java.util.concurrent.LinkedBlockingQueue
import java.util.concurrent.TimeUnit

/** Cấu hình H.264 trong gói avcC: cỡ của trường độ dài, các SPS và PPS. */
class Avcc(b: ByteArray) {
    val lengthSize: Int
    val sps: List<ByteArray>
    val pps: List<ByteArray>
    init {
        require(b.size > 6) { "avcC" }
        lengthSize = (b[4].toInt() and 3) + 1
        var p = 6
        fun sets(count: Int) = List(count) {
            require(p + 2 <= b.size) { "avcC" }
            val n = (b[p].toInt() and 0xff shl 8) or (b[p + 1].toInt() and 0xff)
            p += 2
            require(p + n <= b.size) { "avcC" }
            b.copyOfRange(p, p + n).also { p += n }
        }
        sps = sets(b[5].toInt() and 0x1f)
        require(p < b.size && sps.isNotEmpty()) { "avcC" }
        p += 1
        pps = sets(b[p - 1].toInt() and 0xff)
    }
    val size: Pair<Int, Int> by lazy { spsSize(sps[0]) }
}

/** Cỡ khung (đã làm tròn lên 16 điểm) ghi trong SPS. */
fun spsSize(sps: ByteArray): Pair<Int, Int> {
    // Bỏ byte chống trùng 00 00 03.
    val raw = ArrayList<Byte>()
    sps.forEachIndexed { i, x -> if (!(x.toInt() == 3 && i >= 2 && sps[i - 1].toInt() == 0 && sps[i - 2].toInt() == 0)) raw += x }
    var at = 8
    fun bit() = (raw[at / 8].toInt() shr (7 - at % 8) and 1).also { at++ }
    fun bits(n: Int) = (0 until n).fold(0) { v, _ -> v shl 1 or bit() }
    fun ue(): Int { var z = 0; while (bit() == 0) z++; return (1 shl z) - 1 + bits(z) }
    fun se() = ue().let { if (it % 2 == 1) (it + 1) / 2 else -it / 2 }
    val profile = bits(8)
    at += 16
    ue()
    if (profile in setOf(100, 110, 122, 244, 44, 83, 86, 118, 128)) {
        val chroma = ue()
        if (chroma == 3) bit()
        ue(); ue(); bit()
        if (bit() == 1) repeat(if (chroma == 3) 12 else 8) { i ->
            if (bit() == 1) {
                var last = 8; var next = 8
                repeat(if (i < 6) 16 else 64) { if (next != 0) next = (last + se() + 256) % 256; if (next != 0) last = next }
            }
        }
    }
    ue()
    when (ue()) {
        0 -> ue()
        1 -> { bit(); se(); se(); repeat(ue()) { se() } }
    }
    ue(); bit()
    val w = (ue() + 1) * 16
    val h = (ue() + 1) * 16
    return w to if (bit() == 1) h else h * 2
}

/** Giải mã H.264 và vẽ thẳng ra màn hình ngay khi có khung, không đợi theo giờ. */
class Decoder(private val surface: Surface, private val rotation: Int, private val onFrame: () -> Unit) {
    private class Running(val codec: MediaCodec, val inputs: LinkedBlockingQueue<Int>, val avcc: Avcc, val source: ByteArray)

    private val thread = HandlerThread("decoder").apply { start() }
    @Volatile private var run: Running? = null
    @Volatile private var failure: Exception? = null
    @Volatile private var released = false

    @Synchronized fun configure(avcC: ByteArray) {
        check(!released)
        if (run?.source.contentEquals(avcC)) return
        run?.codec?.release()
        run = null
        val a = Avcc(avcC)
        val (w, h) = a.size
        val codec = MediaCodec.createDecoderByType(MediaFormat.MIMETYPE_VIDEO_AVC)
        val inputs = LinkedBlockingQueue<Int>()
        codec.setCallback(object : MediaCodec.Callback() {
            override fun onInputBufferAvailable(c: MediaCodec, index: Int) { inputs += index }
            override fun onOutputBufferAvailable(c: MediaCodec, index: Int, info: MediaCodec.BufferInfo) {
                // Codec có thể vừa được thả ở luồng khác.
                runCatching { c.releaseOutputBuffer(index, info.size > 0) }.onSuccess { if (info.size > 0) onFrame() }
            }
            override fun onOutputFormatChanged(c: MediaCodec, format: MediaFormat) {}
            override fun onError(c: MediaCodec, e: MediaCodec.CodecException) { failure = e }
        }, Handler(thread.looper))
        val f = MediaFormat.createVideoFormat(MediaFormat.MIMETYPE_VIDEO_AVC, w, h)
        f.setByteBuffer("csd-0", annexB(a.sps))
        f.setByteBuffer("csd-1", annexB(a.pps))
        f.setInteger(MediaFormat.KEY_MAX_INPUT_SIZE, maxOf(w * h, 1 shl 20))
        f.setInteger(MediaFormat.KEY_PRIORITY, 0)
        f.setInteger(MediaFormat.KEY_ROTATION, rotation)
        if (Build.VERSION.SDK_INT >= 30 && codec.codecInfo.getCapabilitiesForType(MediaFormat.MIMETYPE_VIDEO_AVC).isFeatureSupported(FEATURE_LowLatency))
            f.setInteger(MediaFormat.KEY_LOW_LATENCY, 1)
        try {
            codec.configure(f, surface, null, 0)
            codec.start()
        } catch (e: Exception) { codec.release(); throw e }
        run = Running(codec, inputs, a, avcC)
    }
    private fun annexB(units: List<ByteArray>): ByteBuffer =
        ByteBuffer.allocateDirect(units.sumOf { it.size + 4 }).apply { units.forEach { put(START).put(it) }; flip() }

    /** Đưa một khung vào. Bộ giải mã chậm thì hàm này đợi, để server biết mà gửi thưa đi. */
    fun feed(d: ByteArray, key: Boolean) {
        failure?.let { throw it }
        val r = run ?: return
        val index = r.inputs.poll(2, TimeUnit.SECONDS) ?: throw IOException("decoder stuck")
        val out = r.codec.getInputBuffer(index)!!
        out.clear()
        var p = 0
        val k = r.avcc.lengthSize
        while (p + k <= d.size) {
            var n = 0
            repeat(k) { n = n shl 8 or (d[p + it].toInt() and 0xff) }
            p += k
            if (n < 0 || p + n > d.size) throw IOException("bad frame")
            out.put(START).put(d, p, n)
            p += n
        }
        r.codec.queueInputBuffer(index, 0, out.position(), System.nanoTime() / 1000, if (key) MediaCodec.BUFFER_FLAG_KEY_FRAME else 0)
    }

    @Synchronized fun release() {
        released = true
        run?.codec?.release()
        run = null
        thread.quitSafely()
    }
    private companion object { val START = byteArrayOf(0, 0, 0, 1) }
}
