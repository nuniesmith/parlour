import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.withTimeoutOrNull
import kotlinx.serialization.json.*
import parlour.api.*

/** What a listener reads when their wallet can't be used. */
internal class WalletProblem(message: String) : Exception(message)

/** A connection to one relay. Every call fails once it is closed. */
interface Relay {
    suspend fun send(text: String)
    /** The next message. */
    suspend fun next(): String
    fun close()
}

/** What paying asks of the phone. */
interface Purse {
    /** Opens a `wss` address. */
    suspend fun relay(address: String): Relay
    /** Gets an `https` address, without the sign-in. */
    suspend fun fetch(address: String): String
    /** From the system's secure source. */
    fun random(size: Int): ByteArray
    /** Seconds since 1970. */
    fun now(): Long
    /** Reads from the phone's secure storage, which is never synced or backed up. */
    fun load(name: String): String?
    /** A null [text] removes it. False: it wasn't written. */
    fun store(name: String, text: String?): Boolean
    /** Removes everything whose name starts with [prefix]. */
    fun forget(prefix: String)
}

/** The address a wallet app gives for Nostr Wallet Connect (NIP-47). It can
 *  spend money: it stays in the phone's secure storage (D53). */
internal class WalletAddress(val text: String) {
    val service: String
    val relays: List<String>
    val secret: ByteArray

    init {
        val from = text.trim()
        val scheme = SCHEMES.firstOrNull { from.startsWith(it, ignoreCase = true) } ?: throw WalletProblem(WRONG)
        val rest = from.drop(scheme.length)
        service = rest.substringBefore('?').trimEnd('/').lowercase()
        val fields = rest.substringAfter('?', "").split('&').map { it.substringBefore('=') to percentDecoded(it.substringAfter('=', "")) }
        relays = fields.filter { it.first == "relay" && it.second.startsWith("wss://") }.map { it.second }
        val key = fields.firstOrNull { it.first == "secret" }?.second.orEmpty()
        if (!service.isKey || !key.isKey) throw WalletProblem(WRONG)
        if (relays.isEmpty()) throw WalletProblem("This wallet has no secure relay address, so Parlour can't reach it.")
        secret = key.unhex()
    }

    private val String.isKey get() = length == 64 && all { it in '0'..'9' || it in 'a'..'f' || it in 'A'..'F' }

    private companion object {
        val SCHEMES = listOf("nostr+walletconnect://", "nostr+walletconnect:")
        const val WRONG = "That isn't a wallet address. It starts with nostr+walletconnect://"
    }
}

private fun percentDecoded(text: String): String {
    val bytes = mutableListOf<Byte>()
    var i = 0
    while (i < text.length) {
        val code = if (text[i] == '%' && i + 2 < text.length) text.substring(i + 1, i + 3).toIntOrNull(16) else null
        if (code != null) { bytes.add(code.toByte()); i += 3 }
        else { bytes.addAll(text[i].toString().encodeToByteArray().toList()); i++ }
    }
    return bytes.toByteArray().decodeToString()
}

/** How the wallet answered one request. */
internal sealed class Answer {
    data class Done(val result: JsonObject) : Answer()
    /** The wallet said no, or never got the request: no money moved. */
    data class Refused(val code: String, val message: String) : Answer()
    /** Nothing came back. The money may have gone. */
    data object Silent : Answer()
}

/** An open connection to a wallet. */
internal class Wallet private constructor(private val address: WalletAddress, private val purse: Purse, private val relay: Relay, val can: Set<String>) {
    private val seal = Sealed(address.secret, address.service)

    fun close() = relay.close()

    suspend fun ask(method: String, params: JsonObject, wait: Long = 60_000): Answer {
        val body = buildJsonObject { put("method", method); put("params", params) }.toString()
        val event = NostrEvent.signed(address.secret, purse.now(), 23194, listOf(listOf("p", address.service), listOf("encryption", "nip44_v2"),
            // A request that arrives late must not pay after the listener was told it is unknown.
            listOf("expiration", (purse.now() + wait / 1000).toString())), seal.seal(body, purse.random(32)), purse.random(32))
        val name = event.id.take(16)
        try {
            relay.send(buildJsonArray { add("REQ"); add(name); addJsonObject {
                putJsonArray("kinds") { add(23195) }; putJsonArray("authors") { add(address.service) }; putJsonArray("#e") { add(event.id) }
            } }.toString())
        } catch (e: CancellationException) { throw e }
        catch (_: Exception) { return Answer.Refused("UNREACHABLE", "The wallet's relay closed the connection.") }
        return try {
            relay.send(buildJsonArray { add("EVENT"); add(event.json) }.toString())
            withTimeoutOrNull(wait) { answer(event.id, method) } ?: Answer.Silent
        } catch (e: CancellationException) { throw e }
        catch (_: Exception) { Answer.Silent }
    }

    private suspend fun answer(request: String, method: String): Answer {
        while (true) {
            val message = parsed(relay.next()) ?: continue
            when (message.word(0)) {
                // The relay turned the request away before the wallet saw it.
                "OK" -> if (message.word(1) == request && message.getOrNull(2)?.jsonPrimitive?.booleanOrNull == false)
                    return Answer.Refused("UNREACHABLE", "The wallet's relay refused the request.")
                "EVENT" -> {
                    val event = message.getOrNull(2)?.let { NostrEvent.read(it, address.service) } ?: continue
                    if (event.kind != 23195 || event.tag("e") != request) continue
                    val said = try { Json.parseToJsonElement(seal.open(event.content)).jsonObject } catch (_: Exception) { continue }
                    if ((said["result_type"] as? JsonPrimitive)?.content?.let { it != method } == true) continue
                    (said["error"] as? JsonObject)?.let { error ->
                        fun text(name: String) = (error[name] as? JsonPrimitive)?.contentOrNull.orEmpty()
                        return Answer.Refused(text("code"), text("message"))
                    }
                    return Answer.Done(said["result"] as? JsonObject ?: continue)
                }
            }
        }
    }

    companion object {
        /** Fails with a [WalletProblem] that says why. */
        suspend fun open(address: WalletAddress, purse: Purse): Wallet {
            for (place in address.relays) {
                val relay = try { withTimeoutOrNull(10_000) { purse.relay(place) } }
                    catch (e: CancellationException) { throw e }
                    catch (_: Exception) { null } ?: continue
                try {
                    val info = withTimeoutOrNull(10_000) { info(address, relay) }
                    if (info != null) {
                        // No tag means only the old encryption, which doesn't show a changed message.
                        if ("nip44_v2" !in info.tag("encryption").orEmpty().split(' '))
                            throw WalletProblem("This wallet only offers an older connection that Parlour doesn't use. Update the wallet, or choose another.")
                        return Wallet(address, purse, relay, info.content.split(' ', '\n').filter { it.isNotEmpty() }.toSet())
                    }
                } catch (e: WalletProblem) { relay.close(); throw e }
                catch (e: CancellationException) { relay.close(); throw e }
                catch (_: Exception) { /* The next relay may do better. */ }
                relay.close()
            }
            throw WalletProblem("Could not reach your wallet. Check the connection, and that the wallet is online.")
        }

        private suspend fun info(address: WalletAddress, relay: Relay): NostrEvent? {
            relay.send(buildJsonArray { add("REQ"); add("info"); addJsonObject {
                putJsonArray("kinds") { add(13194) }; putJsonArray("authors") { add(address.service) }; put("limit", 1)
            } }.toString())
            while (true) {
                val message = parsed(relay.next()) ?: continue
                if (message.word(1) != "info") continue
                when (message.word(0)) {
                    "EVENT" -> message.getOrNull(2)?.let { NostrEvent.read(it, address.service) }?.takeIf { it.kind == 13194 }?.let { return it }
                    "EOSE", "CLOSED" -> return null
                }
            }
        }

        private fun parsed(text: String) = try { Json.parseToJsonElement(text) as? JsonArray } catch (_: Exception) { null }
        private fun JsonArray.word(at: Int) = (getOrNull(at) as? JsonPrimitive)?.contentOrNull
    }
}

/** The sum a Lightning invoice asks for, in thousandths of a sat. Null when it
 *  names none, or isn't one for real bitcoin. */
internal fun invoiceMsats(invoice: String): Long? {
    val text = invoice.lowercase()
    val part = text.substringBeforeLast('1', "")
    if (!part.startsWith("lnbc")) return null
    val match = Regex("lnbc([0-9]{1,12})([munp]?)").matchEntire(part) ?: return null
    val number = match.groupValues[1].toLong()
    return when (match.groupValues[2]) {
        "m" -> number * 100_000_000
        "u" -> number * 100_000
        "n" -> number * 100
        "p" -> if (number % 10 == 0L) number / 10 else null
        else -> if (number <= 21_000_000) number * 100_000_000_000 else null
    }
}

/** Each recipient's sats out of [sats]: percentage fees first, then the rest by
 *  shares. What rounding leaves goes to the largest share, so it adds up. */
internal fun split(sats: Long, recipients: List<ValueRecipient>): List<Pair<ValueRecipient, Long>> {
    val fees = recipients.filter { it.fee && it.split > 0 }.map { it to sats * minOf(it.split, 100L) / 100 }
    val shares = recipients.filter { !it.fee && it.split > 0 }
    val rest = sats - fees.sumOf { it.second }
    // Fees that take everything leave the shares nothing to be worked out of.
    if (rest < 0 || (shares.isEmpty() && fees.isEmpty())) return emptyList()
    val all = shares.sumOf { it.split }
    val parts = shares.map { it to rest * it.split / all }.toMutableList()
    if (parts.isNotEmpty()) {
        val largest = parts.indices.maxBy { parts[it].first.split }
        parts[largest] = parts[largest].first to parts[largest].second + rest - parts.sumOf { it.second }
    }
    return (parts + fees).filter { it.second > 0 }
}
