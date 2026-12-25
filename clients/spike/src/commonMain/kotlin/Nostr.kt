import fr.acinq.secp256k1.Secp256k1
import kotlin.io.encoding.Base64
import kotlin.io.encoding.ExperimentalEncodingApi
import kotlinx.serialization.json.*

/* What Nostr Wallet Connect needs of Nostr: signed events (NIP-01) and their
 * encryption (NIP-44 version 2). The curve is libsecp256k1's; the rest is here,
 * and checked against the published test vectors. */

internal fun ByteArray.hex() = joinToString("") { (it.toInt() and 0xff).toString(16).padStart(2, '0') }

internal fun String.unhex(): ByteArray {
    require(length % 2 == 0 && all { it in '0'..'9' || it in 'a'..'f' || it in 'A'..'F' })
    return ByteArray(length / 2) { substring(it * 2, it * 2 + 2).toInt(16).toByte() }
}

private val ROUND = intArrayOf(
    0x428a2f98, 0x71374491, -0x4a3f0431, -0x164a245b, 0x3956c25b, 0x59f111f1, -0x6dc07d5c, -0x54e3a12b,
    -0x27f85568, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, -0x7f214e02, -0x6423f959, -0x3e640e8c,
    -0x1b64963f, -0x1041b87a, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    -0x67c1aeae, -0x57ce3993, -0x4ffcd838, -0x40a68039, -0x391ff40d, -0x2a586eb9, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, -0x7e3d36d2, -0x6d8dd37b,
    -0x5d40175f, -0x57e599b5, -0x3db47490, -0x3893ae5d, -0x2e6d17e7, -0x2966f9dc, -0xbf1ca7b, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, -0x7b3787ec, -0x7338fdf8, -0x6f410006, -0x5baf9315, -0x41065c09, -0x398e870e)

internal fun sha256(data: ByteArray): ByteArray {
    val state = intArrayOf(0x6a09e667, -0x4498517b, 0x3c6ef372, -0x5ab00ac6, 0x510e527f, -0x64fa9774, 0x1f83d9ab, 0x5be0cd19)
    val padded = data.copyOf((data.size + 9 + 63) / 64 * 64)
    padded[data.size] = 0x80.toByte()
    val bits = data.size.toLong() * 8
    for (i in 0..7) padded[padded.size - 1 - i] = (bits ushr (8 * i)).toByte()
    val w = IntArray(64)
    for (block in padded.indices step 64) {
        for (i in 0..15) w[i] = (0..3).fold(0) { word, j -> (word shl 8) or (padded[block + i * 4 + j].toInt() and 0xff) }
        for (i in 16..63) {
            val a = w[i - 15]; val b = w[i - 2]
            w[i] = w[i - 16] + (a.rotateRight(7) xor a.rotateRight(18) xor (a ushr 3)) + w[i - 7] +
                (b.rotateRight(17) xor b.rotateRight(19) xor (b ushr 10))
        }
        val v = state.copyOf()
        for (i in 0..63) {
            val one = v[7] + (v[4].rotateRight(6) xor v[4].rotateRight(11) xor v[4].rotateRight(25)) +
                ((v[4] and v[5]) xor (v[4].inv() and v[6])) + ROUND[i] + w[i]
            val two = (v[0].rotateRight(2) xor v[0].rotateRight(13) xor v[0].rotateRight(22)) +
                ((v[0] and v[1]) xor (v[0] and v[2]) xor (v[1] and v[2]))
            for (j in 7 downTo 1) v[j] = v[j - 1]
            v[4] += one
            v[0] = one + two
        }
        for (i in 0..7) state[i] += v[i]
    }
    return ByteArray(32) { (state[it / 4] ushr (24 - 8 * (it % 4))).toByte() }
}

internal fun hmac(key: ByteArray, data: ByteArray): ByteArray {
    val block = (if (key.size > 64) sha256(key) else key).copyOf(64)
    fun pad(with: Int) = ByteArray(64) { (block[it].toInt() xor with).toByte() }
    return sha256(pad(0x5c) + sha256(pad(0x36) + data))
}

private fun expand(key: ByteArray, info: ByteArray, length: Int): ByteArray {
    var last = ByteArray(0)
    var all = ByteArray(0)
    var i = 1
    while (all.size < length) { last = hmac(key, last + info + byteArrayOf(i++.toByte())); all += last }
    return all.copyOf(length)
}

/** RFC 8439, its counter from 0. */
internal fun chacha20(key: ByteArray, nonce: ByteArray, data: ByteArray): ByteArray {
    fun word(from: ByteArray, at: Int) = (3 downTo 0).fold(0) { word, j -> (word shl 8) or (from[at * 4 + j].toInt() and 0xff) }
    val start = IntArray(16)
    intArrayOf(0x61707865, 0x3320646e, 0x79622d32, 0x6b206574).copyInto(start)
    for (i in 0..7) start[4 + i] = word(key, i)
    for (i in 0..2) start[13 + i] = word(nonce, i)
    val out = ByteArray(data.size)
    for (block in data.indices step 64) {
        start[12] = block / 64
        val s = start.copyOf()
        fun quarter(a: Int, b: Int, c: Int, d: Int) {
            s[a] += s[b]; s[d] = (s[d] xor s[a]).rotateLeft(16)
            s[c] += s[d]; s[b] = (s[b] xor s[c]).rotateLeft(12)
            s[a] += s[b]; s[d] = (s[d] xor s[a]).rotateLeft(8)
            s[c] += s[d]; s[b] = (s[b] xor s[c]).rotateLeft(7)
        }
        repeat(10) {
            quarter(0, 4, 8, 12); quarter(1, 5, 9, 13); quarter(2, 6, 10, 14); quarter(3, 7, 11, 15)
            quarter(0, 5, 10, 15); quarter(1, 6, 11, 12); quarter(2, 7, 8, 13); quarter(3, 4, 9, 14)
        }
        for (i in 0 until minOf(64, data.size - block))
            out[block + i] = (data[block + i].toInt() xor ((s[i / 4] + start[i / 4]) ushr (8 * (i % 4)))).toByte()
    }
    return out
}

/** NIP-44 version 2, between a secret key and someone's public key. */
@OptIn(ExperimentalEncodingApi::class)
internal class Sealed(private val conversation: ByteArray) {
    constructor(secret: ByteArray, theirs: String) : this(hmac("nip44-v2".encodeToByteArray(),
        // An x-only key stands for its even point. The shared point's x is all that counts.
        Secp256k1.pubKeyTweakMul(byteArrayOf(2) + theirs.unhex(), secret).let(Secp256k1::pubKeyCompress).copyOfRange(1, 33)))

    private class Keys(all: ByteArray) {
        val cipher = all.copyOfRange(0, 32)
        val nonce = all.copyOfRange(32, 44)
        val mac = all.copyOfRange(44, 76)
    }
    private fun keys(nonce: ByteArray) = Keys(expand(conversation, nonce, 76))

    /** [nonce]: 32 bytes from the system's secure source, never used twice. */
    fun seal(text: String, nonce: ByteArray): String {
        require(nonce.size == 32)
        val plain = text.encodeToByteArray()
        require(plain.size in 1..MOST)
        val padded = byteArrayOf((plain.size shr 8).toByte(), plain.size.toByte()) + plain.copyOf(paddedLength(plain.size))
        val keys = keys(nonce)
        val hidden = chacha20(keys.cipher, keys.nonce, padded)
        return Base64.encode(byteArrayOf(2) + nonce + hidden + hmac(keys.mac, nonce + hidden))
    }

    /** Fails on anything not sealed with this key, or changed since. */
    fun open(sealed: String): String {
        require(sealed.length in 132..90_000 && sealed[0] != '#')
        val all = Base64.decode(sealed)
        require(all.size >= 99 && all[0] == 2.toByte())
        val nonce = all.copyOfRange(1, 33)
        val hidden = all.copyOfRange(33, all.size - 32)
        val keys = keys(nonce)
        val mac = hmac(keys.mac, nonce + hidden)
        require((0..31).fold(0) { diff, i -> diff or (mac[i].toInt() xor all[all.size - 32 + i].toInt()) } == 0)
        val padded = chacha20(keys.cipher, keys.nonce, hidden)
        val length = (padded[0].toInt() and 0xff shl 8) or (padded[1].toInt() and 0xff)
        require(length > 0 && padded.size == 2 + paddedLength(length))
        return padded.decodeToString(2, 2 + length, throwOnInvalidSequence = true)
    }

    companion object {
        /** Longer texts have another form, which no wallet message needs. */
        private const val MOST = 65535
        internal fun paddedLength(length: Int): Int {
            if (length <= 32) return 32
            val power = 1 shl (32 - (length - 1).countLeadingZeroBits())
            val chunk = if (power <= 256) 32 else power / 8
            return chunk * ((length - 1) / chunk + 1)
        }
    }
}

internal data class NostrEvent(val id: String, val author: String, val at: Long, val kind: Int, val tags: List<List<String>>, val content: String, val signature: String) {
    fun tag(name: String) = tags.firstOrNull { it.firstOrNull() == name }?.getOrNull(1)

    val json get() = buildJsonObject {
        put("id", id); put("pubkey", author); put("created_at", at); put("kind", kind)
        put("tags", tags.json); put("content", content); put("sig", signature)
    }

    companion object {
        private val List<List<String>>.json get() = buildJsonArray { forEach { tag -> addJsonArray { tag.forEach { add(it) } } } }

        private fun id(author: String, at: Long, kind: Int, tags: List<List<String>>, content: String) =
            sha256(buildJsonArray { add(0); add(author); add(at); add(kind); add(tags.json); add(content) }.toString().encodeToByteArray())

        fun key(secret: ByteArray) = Secp256k1.pubKeyCompress(Secp256k1.pubkeyCreate(secret)).copyOfRange(1, 33).hex()

        fun signed(secret: ByteArray, at: Long, kind: Int, tags: List<List<String>>, content: String, random: ByteArray): NostrEvent {
            val author = key(secret)
            val id = id(author, at, kind, tags, content)
            return NostrEvent(id.hex(), author, at, kind, tags, content, Secp256k1.signSchnorr(id, secret, random).hex())
        }

        /** Null unless [author] signed it as it stands: a relay may send anything. */
        fun read(source: JsonElement, author: String): NostrEvent? = try {
            val from = source.jsonObject
            fun text(name: String) = from.getValue(name).jsonPrimitive.content
            val event = NostrEvent(text("id"), text("pubkey"), text("created_at").toLong(), text("kind").toInt(),
                from.getValue("tags").jsonArray.map { tag -> tag.jsonArray.map { it.jsonPrimitive.content } }, text("content"), text("sig"))
            val id = id(event.author, event.at, event.kind, event.tags, event.content)
            event.takeIf { it.author == author && it.id == id.hex() && Secp256k1.verifySchnorr(it.signature.unhex(), id, author.unhex()) }
        } catch (_: Exception) { null }
    }
}
