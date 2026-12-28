import androidx.compose.runtime.*
import kotlin.uuid.ExperimentalUuidApi
import kotlin.uuid.Uuid
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.MainScope
import kotlinx.coroutines.launch
import kotlinx.serialization.Serializable
import kotlinx.serialization.encodeToString
import kotlinx.serialization.json.*
import parlour.api.*

/** What to pay for: a show, or one of its episodes. */
internal data class Payee(val show: String, val showTitle: String, val value: ValueBlock, val episode: String? = null, val episodeTitle: String? = null, val guid: String? = null)

internal enum class Share { WAITING, SENDING, PAID, FAILED, UNCONFIRMED }

/** One recipient's part of a boost. */
@Serializable
internal data class Part(val name: String, val address: String, val node: Boolean, val sats: Long, val state: Share = Share.WAITING,
                         val why: String? = null, val customKey: String? = null, val customValue: String? = null, val invoice: String? = null)

/** A boost as this phone keeps it, until the server has it and nothing about it is open. */
@Serializable
internal data class Boost(val id: String, val show: String, val showTitle: String, val episode: String?, val episodeTitle: String?, val sats: Long,
                          val message: String?, val at: Long, val parts: List<Part>, val told: Boolean = false, val action: String = "boost") {
    fun count(state: Share) = parts.count { it.state == state }
    val paid get() = parts.filter { it.state == Share.PAID }.sumOf { it.sats }
    val open get() = parts.any { it.state == Share.UNCONFIRMED }
}

/** Sats while listening (D156). The [rate], in sats a minute, and the [limit] for a
 *  month are the same for every one of the [shows] it is on for. */
@Serializable
internal data class Stream(val shows: Set<String> = emptySet(), val rate: Long = 10, val limit: Long = 5_000, val month: String = "", val spent: Long = 0,
                           /** Listened to and not paid for yet, in ms, by show. */
                           val owed: Map<String, Long> = emptyMap(),
                           /** What was [spent] in other months: a phone's date can be changed, and changed back. */
                           val others: Map<String, Long> = emptyMap())

/** Paying each minute would cost more in network fees, and flood the show. */
internal const val STREAM_MINUTES = 10
internal const val MOST_A_MINUTE = 1_000L

/** The profile's own wallet, and paying from it (D53). [name]: whose, on which server. */
@Stable
internal class Boosts(private var api: Phone, private val purse: Purse, private val name: String) {
    private val wire = Json { ignoreUnknownKeys = true }
    private var address by mutableStateOf(purse.load("$name/wallet")?.let { try { WalletAddress(it) } catch (_: WalletProblem) { null } })
    val connected get() = address != null

    /** The boost being sent, or the last one. */
    var current by mutableStateOf<Boost?>(null)
        private set
    var sending by mutableStateOf(false)
        private set
    /** Why the last thing asked for didn't work. */
    var problem by mutableStateOf<String?>(null)
        private set
    var connecting by mutableStateOf(false)
        private set
    /** A payment goes on when its page, or the screen, is left. */
    private val scope = MainScope()

    private fun work(block: suspend () -> Unit) {
        problem = null
        scope.launch {
            try { block() }
            catch (e: CancellationException) { throw e }
            catch (e: WalletProblem) { problem = e.message }
            catch (_: Exception) { problem = "Something went wrong. Check your wallet before you try again." }
        }
    }
    fun startConnecting(text: String) {
        if (connecting) return
        connecting = true
        work { try { connect(text) } finally { connecting = false } }
    }
    fun start(to: Payee, sats: Long, message: String, sender: String) { if (!sending) work { send(to, sats, message, sender) } }
    fun startSettling() = work { settle() }
    /** Clears away the last boost's result. */
    fun again() { if (!sending) { current = null; problem = null } }

    var stream by mutableStateOf((try { purse.load("$name/stream")?.let { wire.decodeFromString<Stream>(it) } } catch (_: Exception) { null }) ?: Stream())
        private set
    /** Why the last payment while listening wasn't made, or not in full. */
    var streamProblem by mutableStateOf<String?>(null)
        private set
    private var streaming = false
    private val month get() = isoTime(purse.now() * 1000).take(7)
    /** Sent while listening this month, from this phone. */
    val streamed get() = if (stream.month == month) stream.spent else stream.others[month] ?: 0
    val streamFull get() = streamed + stream.rate * STREAM_MINUTES > stream.limit

    private fun streams(to: Stream): Boolean {
        if (!purse.store("$name/stream", wire.encodeToString(to))) return false
        stream = to
        return true
    }
    fun startStream(show: String, rate: Long, limit: Long) {
        streamProblem = if (streams(stream.copy(shows = stream.shows + show, rate = rate, limit = limit))) null else "Could not save to this phone."
    }
    fun stopStream(show: String) {
        // It stops now, whether or not that could be written down.
        val to = stream.copy(shows = stream.shows - show, owed = stream.owed - show)
        if (!streams(to)) stream = to
        streamProblem = null
    }

    /** [ms] more of [to] were played, on the clock and not in the episode. Pays for every ten minutes. */
    fun heard(to: Payee, ms: Long) {
        if (!connected || to.show !in stream.shows || ms <= 0) return
        val before = stream.owed[to.show] ?: 0
        val owed = before + ms
        val batch = STREAM_MINUTES * 60_000L
        if (owed < batch) {
            val next = stream.copy(owed = stream.owed + (to.show to owed))
            // Written once a minute: this is called twice a second.
            if (owed / 60_000 != before / 60_000) streams(next) else stream = next
            return
        }
        val sats = stream.rate * STREAM_MINUTES
        val full = streamFull || streaming
        // Counted before it is sent, so a crash can't pass the limit.
        val saved = streams(stream.copy(owed = stream.owed + (to.show to 0), month = month, spent = streamed + if (full) 0 else sats,
            others = stream.others + (stream.month to stream.spent)))
        if (!saved) { stream = stream.copy(owed = stream.owed + (to.show to 0)); streamProblem = "Could not save to this phone."; return }
        if (full) return
        val from = address ?: return
        streaming = true
        scope.launch {
            var gone = 0L
            try {
                val boost = pay(from, to, sats, null, "", "stream") {}
                gone = boost.parts.filter { it.state == Share.PAID || it.state == Share.UNCONFIRMED }.sumOf { it.sats }
                streamProblem = boost.parts.firstNotNullOfOrNull { it.why }
            } catch (e: CancellationException) { throw e }
            catch (e: WalletProblem) { streamProblem = e.message }
            catch (_: Exception) { gone = sats; streamProblem = "Something went wrong. Check your wallet." }
            finally {
                streaming = false
                // What wasn't sent isn't made up for later, and doesn't count.
                if (gone < sats && stream.month == month) streams(stream.copy(spent = (stream.spent - (sats - gone)).coerceAtLeast(0)))
            }
        }
    }

    private var journal: List<Boost> = (try { purse.load("$name/boosts")?.let { wire.decodeFromString<List<Boost>>(it) } } catch (_: Exception) { null }).orEmpty()
        // The app ended while the wallet had these. They may have been paid.
        .map { boost -> boost.copy(parts = boost.parts.map { when (it.state) {
            Share.SENDING -> it.copy(state = Share.UNCONFIRMED)
            Share.WAITING -> it.copy(state = Share.FAILED)
            else -> it
        } }) }

    private fun keep(boost: Boost?, id: String = boost!!.id): Boolean {
        val rows = journal.filter { it.id != id } + listOfNotNull(boost)
        if (!purse.store("$name/boosts", wire.encodeToString(rows))) return false
        journal = rows
        return true
    }

    /** Tries the address, then keeps it. Fails with a [WalletProblem]. */
    suspend fun connect(text: String) {
        val asked = WalletAddress(text)
        val wallet = Wallet.open(asked, purse)
        wallet.close()
        if ("pay_invoice" !in wallet.can && "pay_keysend" !in wallet.can)
            throw WalletProblem("This connection isn't allowed to pay. Make one in your wallet that is, with a spending limit.")
        if (!purse.store("$name/wallet", asked.text.trim())) throw WalletProblem("Could not save to this phone's secure storage.")
        address = asked
    }

    fun disconnect() {
        if (!purse.store("$name/wallet", null)) return
        address = null
        // Another wallet starts with every show off. This month's sum stays.
        streams(stream.copy(shows = emptySet(), owed = emptyMap()))
    }

    /** Pays once. What it couldn't pay isn't tried again: the listener decides that. */
    suspend fun send(to: Payee, sats: Long, message: String, sender: String) {
        val from = address ?: throw WalletProblem("Connect a wallet first.")
        if (sending) return
        sending = true
        try { pay(from, to, sats, message.trim().ifEmpty { null }, sender.trim(), "boost") { current = it } }
        finally { sending = false }
    }

    /** [seen] gets each step. */
    @OptIn(ExperimentalUuidApi::class)
    private suspend fun pay(from: WalletAddress, to: Payee, sats: Long, message: String?, sender: String, action: String, seen: (Boost) -> Unit): Boost {
        val parts = split(sats, to.value.recipients).map { (who, share) ->
            Part(who.name ?: who.address.take(24), who.address, who.type == "node", share, customKey = who.customKey, customValue = who.customValue) }
        if (parts.isEmpty()) throw WalletProblem("This show names nobody to pay.")
        val wallet = Wallet.open(from, purse)
        try {
            var boost = Boost(Uuid.random().toString(), to.show, to.showTitle, to.episode, to.episodeTitle, sats, message, purse.now(), parts, action = action)
            seen(boost)
            fun part(i: Int, to: Part) { boost = boost.copy(parts = boost.parts.mapIndexed { at, old -> if (at == i) to else old }); seen(boost) }
            for (i in parts.indices) {
                val ready = try { prepared(boost, parts[i], to, sender, wallet) }
                    catch (e: CancellationException) { throw e }
                    catch (e: WalletProblem) { part(i, parts[i].copy(state = Share.FAILED, why = e.message)); continue }
                    catch (_: Exception) { part(i, parts[i].copy(state = Share.FAILED, why = "Could not reach their payment address.")); continue }
                // Written down before the money moves, so a crash can't hide it.
                part(i, ready.first.copy(state = Share.SENDING))
                if (!keep(boost)) { part(i, parts[i].copy(state = Share.FAILED, why = "Could not save to this phone.")); break }
                part(i, ready.first.after(wallet.ask(ready.second, ready.third)))
                keep(boost)
            }
            // Nothing was sent to those after a failed save.
            boost = boost.copy(parts = boost.parts.map { if (it.state == Share.WAITING) it.copy(state = Share.FAILED) else it })
            seen(boost)
            if (boost.count(Share.PAID) + boost.count(Share.UNCONFIRMED) == 0) keep(null, boost.id) else { keep(boost); tell() }
            return boost
        } finally { wallet.close() }
    }

    private fun Part.after(answer: Answer) = when (answer) {
        is Answer.Done -> copy(state = Share.PAID, invoice = null)
        Answer.Silent -> copy(state = Share.UNCONFIRMED)
        // The wallet broke off, which doesn't say that the payment did.
        is Answer.Refused -> if (answer.code in listOf("INTERNAL", "OTHER", "")) copy(state = Share.UNCONFIRMED)
            else copy(state = Share.FAILED, invoice = null, why = reason(answer))
    }

    private fun reason(answer: Answer.Refused) = when (answer.code) {
        "INSUFFICIENT_BALANCE" -> "Your wallet doesn't hold enough."
        "QUOTA_EXCEEDED" -> "This is over the wallet connection's spending limit."
        "RESTRICTED", "UNAUTHORIZED" -> "Your wallet didn't allow it. Connect it again."
        "NOT_IMPLEMENTED" -> "Your wallet can't pay this kind of address."
        "RATE_LIMITED" -> "Your wallet asked to slow down."
        else -> answer.message.take(200).ifEmpty { "The payment failed." }
    }

    /** The part, and the request that pays it. */
    private suspend fun prepared(boost: Boost, part: Part, to: Payee, sender: String, wallet: Wallet): Triple<Part, String, JsonObject> {
        val msats = part.sats * 1000
        if (part.node) {
            if ("pay_keysend" !in wallet.can) throw WalletProblem("Your wallet can't pay this kind of address.")
            // What the show's own tools read (bLIP-10).
            val about = buildJsonObject {
                put("podcast", boost.showTitle); to.guid?.let { put("guid", it) }; boost.episodeTitle?.let { put("episode", it) }
                put("action", boost.action); put("app_name", "Parlour"); put("uuid", boost.id); put("name", part.name)
                put("value_msat", msats); put("value_msat_total", boost.sats * 1000)
                if (sender.isNotEmpty()) put("sender_name", sender); boost.message?.let { put("message", it) }
            }.toString()
            return Triple(part, "pay_keysend", buildJsonObject {
                put("amount", msats); put("pubkey", part.address)
                putJsonArray("tlv_records") {
                    addJsonObject { put("type", 7629169); put("value", about.encodeToByteArray().hex()) }
                    val key = part.customKey?.toLongOrNull()
                    if (key != null && key >= 65536 && part.customValue != null) addJsonObject { put("type", key); put("value", part.customValue.encodeToByteArray().hex()) }
                }
            })
        }
        if ("pay_invoice" !in wallet.can) throw WalletProblem("Your wallet can't pay this kind of address.")
        fun JsonObject.word(name: String) = (get(name) as? JsonPrimitive)?.contentOrNull
        val offer = Json.parseToJsonElement(purse.fetch("https://${part.address.substringAfter('@')}/.well-known/lnurlp/${queryValue(part.address.substringBefore('@'))}")).jsonObject
        val callback = offer.word("callback").orEmpty()
        if (offer.word("tag") != "payRequest" || !callback.startsWith("https://")) throw WalletProblem("Their payment address isn't working.")
        if (msats < (offer.word("minSendable")?.toLongOrNull() ?: 1)) throw WalletProblem("Their share is less than they accept.")
        if (msats > (offer.word("maxSendable")?.toLongOrNull() ?: Long.MAX_VALUE)) throw WalletProblem("Their share is more than they accept.")
        val room = offer.word("commentAllowed")?.toIntOrNull() ?: 0
        val comment = listOfNotNull(boost.message, sender.ifEmpty { null }?.let { "– $it" }).joinToString(" ").take(room)
        val invoice = Json.parseToJsonElement(purse.fetch(callback + (if ('?' in callback) "&" else "?") + "amount=$msats" +
            if (comment.isEmpty()) "" else "&comment=${queryValue(comment)}")).jsonObject.word("pr").orEmpty()
        // Their server writes the invoice, so it could ask for more.
        if (invoiceMsats(invoice) != msats) throw WalletProblem("Their server asked for a different sum, so nothing was sent.")
        return Triple(part.copy(invoice = invoice), "pay_invoice", buildJsonObject { put("invoice", invoice) })
    }

    /** Asks the wallet about payments it gave no answer for, and tells the
     *  server what it hasn't heard. Never pays. */
    suspend fun settle() {
        if (sending) return
        val open = journal.filter { boost -> boost.open && boost.parts.any { it.state == Share.UNCONFIRMED && it.invoice != null } }
        if (open.isNotEmpty()) address?.let { from ->
            try {
                val wallet = Wallet.open(from, purse)
                try {
                    if ("lookup_invoice" in wallet.can) for (boost in open) {
                        val parts = boost.parts.map { part ->
                            if (part.state != Share.UNCONFIRMED || part.invoice == null) return@map part
                            val found = (wallet.ask("lookup_invoice", buildJsonObject { put("invoice", part.invoice) }, 20_000) as? Answer.Done)?.result
                            fun word(name: String) = (found?.get(name) as? JsonPrimitive)?.contentOrNull
                            when {
                                word("state") == "settled" || word("state") == null && !word("settled_at").isNullOrEmpty() && word("settled_at") != "0" -> part.copy(state = Share.PAID, invoice = null)
                                word("state") == "failed" -> part.copy(state = Share.FAILED, invoice = null)
                                else -> part
                            }
                        }
                        if (parts != boost.parts) keep(boost.copy(parts = parts, told = false))
                    }
                } finally { wallet.close() }
            } catch (_: WalletProblem) { /* Another time. */ }
        }
        tell()
    }

    /** Reports to the server what it hasn't heard, and drops what is finished. */
    private suspend fun tell() {
        for (boost in journal) {
            // Its outcome isn't known yet, and the server keeps the first it hears.
            if (boost.count(Share.SENDING) > 0) continue
            var known = boost
            if (!boost.told) try {
                api.paid(boost)
                known = boost.copy(told = true)
                keep(known)
            } catch (e: CancellationException) { throw e }
            catch (_: Exception) { /* Without the server, another time. */ }
            // An answer won't come after this long.
            if (known.told && (!known.open || known.at < purse.now() - 14 * 86_400)) keep(null, known.id)
        }
    }

    companion object {
        private val open = mutableMapOf<String, Boosts>()

        /** The profile's one and only: two would each write their own journal. [api] names the profile, so a payment
         *  that ends after another one was chosen is still recorded for who made it (D173). */
        fun of(api: Phone, purse: Purse, server: String, viewer: String) = open.getOrPut("$server/$viewer") { Boosts(api, purse, "$server/$viewer") }
            .also { it.api = api }

        /** Forgets every wallet used with [server]. */
        fun forget(purse: Purse, server: String) {
            open.keys.filter { it.startsWith("$server/") }.forEach { open.remove(it)?.address = null }
            purse.forget("$server/")
        }
    }
}
