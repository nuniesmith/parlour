import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.advanceUntilIdle
import kotlinx.coroutines.test.resetMain
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.setMain
import kotlinx.coroutines.test.runTest
import kotlinx.serialization.json.*
import parlour.api.*
import kotlin.test.*

@OptIn(kotlinx.coroutines.ExperimentalCoroutinesApi::class)
class BoostsTest {
    private val service = ByteArray(32) { 7 }
    private val phone = ByteArray(32) { 9 }
    private val link = "nostr+walletconnect://${NostrEvent.key(service)}?relay=wss%3A%2F%2Frelay.example&secret=${phone.hex()}"

    /** A wallet behind a relay, and the web around it. */
    private inner class World(var can: String = "pay_invoice pay_keysend lookup_invoice", var encryption: String = "nip44_v2 nip04",
                              var answer: (String, JsonObject) -> JsonObject? = { method, _ -> done(method) }) : Purse {
        val held = mutableMapOf<String, String>()
        val asked = mutableListOf<Pair<String, JsonObject>>()
        val fetched = mutableListOf<String>()
        /** What the phone had written down when the wallet got each request. */
        val before = mutableListOf<String?>()
        var invoice = { msats: Long -> "lnbc${msats / 100}n1pretend" }
        var time = 1_800_000_000L
        private var dice = 0
        override fun random(size: Int) = ByteArray(size) { (++dice).toByte() }
        override fun now() = time
        override fun load(name: String) = held[name]
        override fun store(name: String, text: String?): Boolean { if (text == null) held.remove(name) else held[name] = text; return true }
        override fun forget(prefix: String) { held.keys.removeAll { it.startsWith(prefix) } }
        override suspend fun fetch(address: String): String {
            fetched.add(address)
            return if ("/.well-known/" in address) """{"tag":"payRequest","callback":"https://pay.example/cb?u=1","minSendable":1000,"maxSendable":100000000,"commentAllowed":12}"""
            else """{"pr":"${invoice(address.substringAfter("amount=").substringBefore('&').toLong())}"}"""
        }
        override suspend fun relay(address: String): Relay {
            assertEquals("wss://relay.example", address)
            return object : Relay {
                val out = Channel<String>(Channel.UNLIMITED)
                override suspend fun next() = out.receive()
                override fun close() { out.close() }
                override suspend fun send(text: String) {
                    val message = Json.parseToJsonElement(text).jsonArray
                    if (message[0].jsonPrimitive.content == "REQ" && message[1].jsonPrimitive.content == "info") {
                        out.trySend("""["NOTICE","hello"]""")
                        out.trySend(event("info", NostrEvent.signed(service, time, 13194, listOf(listOf("encryption", encryption)), can, random(32))))
                    } else if (message[0].jsonPrimitive.content == "EVENT") {
                        val request = assertNotNull(NostrEvent.read(message[1], NostrEvent.key(phone)), "signed by the phone")
                        val body = Json.parseToJsonElement(Sealed(service, request.author).open(request.content)).jsonObject
                        val method = body.getValue("method").jsonPrimitive.content
                        before.add(held["me/boosts"])
                        asked.add(method to body.getValue("params").jsonObject)
                        val said = answer(method, body.getValue("params").jsonObject) ?: return
                        val sealed = Sealed(service, request.author).seal(said.toString(), random(32))
                        fun reply(by: ByteArray) = NostrEvent.signed(by, time, 23195, listOf(listOf("p", request.author), listOf("e", request.id)), sealed, random(32))
                        // Someone else's answer comes first, and must not count.
                        out.trySend(event("x", reply(ByteArray(32) { 3 })))
                        out.trySend(event("x", reply(service)))
                    }
                }
            }
        }
        private fun event(name: String, event: NostrEvent) = buildJsonArray { add("EVENT"); add(name); add(event.json) }.toString()
    }

    private fun done(method: String) = buildJsonObject { put("result_type", method); putJsonObject("result") { put("preimage", "00") } }
    private fun no(method: String, code: String) = buildJsonObject { put("result_type", method); putJsonObject("error") { put("code", code); put("message", "no") } }

    private val told = mutableListOf<JsonObject>()
    private var reachable = true
    /** The profile the server has this phone on. */
    private var active = "jo"
    private val api = Phone(token = "t", profile = "jo") { _, path, body, by ->
        if (!reachable) throw Unreachable()
        if (by?.profile != active) throw OtherProfile()
        assertEquals("value/payments", path)
        told.add(Json.parseToJsonElement(body!!).jsonObject)
        "{}"
    }

    private fun to(name: String, split: Long, fee: Boolean = false, node: Boolean = false) =
        ValueRecipient(type = if (node) "node" else "lnaddress", address = if (node) "02" + "ab".repeat(32) else "$name@pay.example", split = split, fee = fee, name = name)
    private fun payee(vararg who: ValueRecipient) = Payee("show-1", "Calm Show", ValueBlock(who.toList()), "ep-1", "Calm one")
    private fun JsonObject.number(name: String) = getValue(name).jsonPrimitive.long

    private suspend fun ready(world: World) = Boosts(api, world, "me").also { it.connect(" $link\n") }

    @Test fun paysEveryoneTheirShare() = runTest {
        val world = World()
        val boosts = ready(world)
        boosts.send(payee(to("host", 90), to("node", 10, node = true), to("app", 1, fee = true)), 1000, "Lovely & long message", "Jo")
        assertEquals(listOf("pay_invoice", "pay_keysend", "pay_invoice"), world.asked.map { it.first })
        assertEquals("lnbc8910n1pretend", world.asked[0].second.getValue("invoice").jsonPrimitive.content)
        assertEquals(99_000, world.asked[1].second.number("amount"))
        val about = world.asked[1].second.getValue("tlv_records").jsonArray[0].jsonObject
        assertEquals(7629169, about.number("type"))
        val said = Json.parseToJsonElement(about.getValue("value").jsonPrimitive.content.unhex().decodeToString()).jsonObject
        assertEquals("Lovely & long message", said.getValue("message").jsonPrimitive.content)
        assertEquals(1_000_000, said.number("value_msat_total"))
        // Their server takes 12 characters.
        assertTrue("https://pay.example/cb?u=1&amount=891000&comment=Lovely%20%26%20lon" in world.fetched, world.fetched.toString())
        assertEquals(1, told.size)
        assertEquals(listOf(1000L, 3L, 0L, 0L), listOf("sats", "paid", "failed", "unconfirmed").map { told[0].number(it) })
        assertEquals("[]", world.held["me/boosts"], "nothing is open")
    }

    @Test fun writesDownEachPaymentBeforeItIsSent() = runTest {
        val world = World()
        ready(world).send(payee(to("a", 1), to("b", 1)), 100, "", "")
        assertTrue("SENDING" in world.before[0]!! && "SENDING" in world.before[1]!! && "PAID" in world.before[1]!!)
        // The app ended there: the first payment may have gone, the second hadn't.
        world.held["me/boosts"] = world.before[0]!!
        told.clear()
        world.answer = { _, _ -> buildJsonObject { putJsonObject("result") { put("state", "pending") } } }
        val again = Boosts(api, world, "me")
        again.settle()
        assertEquals(listOf(0L, 0L, 1L, 1L), listOf("sats", "paid", "failed", "unconfirmed").map { told.single().number(it) })
        assertEquals("lookup_invoice", world.asked.last().first)
        assertEquals(2, world.asked.count { it.first == "pay_invoice" }, "never paid again")
        // The wallet knows more later.
        world.answer = { _, _ -> buildJsonObject { putJsonObject("result") { put("state", "settled") } } }
        again.settle()
        assertEquals(told[0]["id"], told[1]["id"])
        assertEquals(listOf(50L, 1L, 0L), listOf("sats", "paid", "unconfirmed").map { told[1].number(it) })
        assertEquals("[]", world.held["me/boosts"])
    }

    @Test fun silenceIsNotFailure() = runTest {
        val world = World(answer = { method, _ -> if (method == "pay_invoice") null else done(method) })
        val boosts = ready(world)
        boosts.send(payee(to("a", 1), to("b", 1, node = true)), 100, "", "")
        assertEquals(listOf(Share.UNCONFIRMED, Share.PAID), boosts.current!!.parts.map { it.state })
        assertEquals(1, world.asked.count { it.first == "pay_invoice" })
        // Nor is a wallet that broke off.
        world.answer = { method, _ -> no(method, "INTERNAL") }
        boosts.send(payee(to("a", 1)), 100, "", "")
        assertEquals(Share.UNCONFIRMED, boosts.current!!.parts.single().state)
    }

    @Test fun aRefusalIsNotReported() = runTest {
        val world = World(answer = { method, _ -> no(method, "QUOTA_EXCEEDED") })
        val boosts = ready(world)
        boosts.send(payee(to("a", 1)), 100, "", "")
        assertEquals("This is over the wallet connection's spending limit.", boosts.current!!.parts.single().why)
        assertEquals(emptyList(), told)
        assertEquals("[]", world.held["me/boosts"])
    }

    @Test fun neverPaysAnInvoiceForAnotherSum() = runTest {
        val world = World()
        val boosts = ready(world)
        for (bad in listOf("lnbc1010n1x", "lnbc1x", "lntb1000n1x", "lnbc1000m1x", "")) {
            world.invoice = { bad }
            boosts.send(payee(to("a", 1)), 100, "", "")
            assertEquals(Share.FAILED, boosts.current!!.parts.single().state, bad)
        }
        assertEquals(emptyList(), world.asked)
    }

    @Test fun tellsTheServerOnceItCan() = runTest {
        val world = World()
        reachable = false
        ready(world).send(payee(to("a", 1)), 100, "", "")
        reachable = true
        Boosts(api, world, "me").settle()
        assertEquals(100, told.single().number("sats"))
        Boosts(api, world, "me").settle()
        assertEquals(1, told.size)
    }

    @Test fun aPaymentStaysWithWhoMadeIt() = runTest {
        val world = World()
        val boosts = ready(world)
        // Another profile is chosen while the wallet has it.
        world.answer = { method, _ -> active = "mia"; done(method) }
        boosts.send(payee(to("a", 1)), 100, "", "")
        assertEquals(listOf(Share.PAID), boosts.current!!.parts.map { it.state })
        assertEquals(emptyList(), told)
        active = "jo"; boosts.settle()
        assertEquals(100, told.single().number("sats"))
    }

    @Test fun doesNotReportWhatIsStillBeingSent() = runTest {
        val world = World(answer = { _, _ -> null })
        val boosts = ready(world)
        boosts.send(payee(to("a", 1)), 100, "", "")
        val old = told.single()["id"]
        // Asking about the old one ends while the new one is with the wallet.
        val settling = launch { boosts.settle() }
        runCurrent()
        world.answer = { method, _ -> if (method == "pay_invoice") null else done(method) }
        boosts.send(payee(to("a", 1), to("b", 1)), 200, "", "")
        settling.join()
        val new = told.filter { it["id"] != old }
        assertTrue(new.isNotEmpty() && new.all { it.number("unconfirmed") == 2L }, new.toString())
        assertEquals(2, Json.parseToJsonElement(world.held.getValue("me/boosts")).jsonArray.size)
    }

    @Test fun paysForEachTenMinutesListened() = streaming { world, boosts ->
        val show = payee(to("a", 9), to("b", 1, node = true))
        boosts.heard(show, 3_600_000)
        runCurrent()
        assertEquals(emptyList(), world.asked, "off until it is turned on")
        boosts.startStream("show-1", 5, 5000)
        boosts.heard(show, 599_999)
        runCurrent()
        assertEquals(emptyList(), world.asked)
        // What was heard is kept, to the minute, when the app ends.
        val again = Boosts(api, world, "me")
        again.heard(show, 60_000)
        advanceUntilIdle()
        assertEquals(listOf("lnbc450n1pretend", null), world.asked.map { it.second["invoice"]?.jsonPrimitive?.content })
        assertEquals(5_000, world.asked[1].second.number("amount"))
        assertEquals(listOf("\"stream\"", "50", "\"ep-1\""), listOf("action", "sats", "episode_id").map { told.single()[it].toString() })
        assertEquals(50, again.streamed)
        assertNull(again.current, "not shown as a boost")
        again.stopStream("show-1")
        again.heard(show, 3_600_000)
        advanceUntilIdle()
        assertEquals(1, told.size)
    }

    @Test fun neverPassesTheMonthsLimit() = streaming { world, boosts ->
        boosts.startStream("show-1", 10, 250)
        suspend fun listen() { boosts.heard(payee(to("a", 1)), 600_000); advanceUntilIdle() }
        repeat(4) { listen() }
        assertEquals(2, world.asked.size)
        assertTrue(boosts.streamFull)
        world.time += 40 * 86_400
        assertEquals(0, boosts.streamed)
        listen()
        assertEquals(3, world.asked.size)
        assertEquals(100, boosts.streamed)
        // The phone's date was wrong, and is set back.
        world.time -= 40 * 86_400
        assertTrue(Boosts(api, world, "me").streamFull, "also after the app started again")
        repeat(2) { listen() }
        assertEquals(3, world.asked.size)
        world.time += 40 * 86_400
        assertEquals(100, boosts.streamed)
    }

    @Test fun onlyWhatMayHaveGoneCountsTowardsTheLimit() = streaming { world, boosts ->
        boosts.startStream("show-1", 10, 250)
        world.answer = { method, _ -> no(method, "INSUFFICIENT_BALANCE") }
        repeat(5) { boosts.heard(payee(to("a", 1)), 600_000); advanceUntilIdle() }
        assertEquals(0, boosts.streamed)
        assertEquals("Your wallet doesn't hold enough.", boosts.streamProblem)
        world.answer = { _, _ -> null }
        repeat(5) { boosts.heard(payee(to("a", 1)), 600_000); advanceUntilIdle() }
        assertEquals(200, boosts.streamed)
        assertEquals(7, world.asked.size)
        // Another wallet starts with every show off, and this month's sum.
        boosts.disconnect(); boosts.connect(link)
        assertEquals(emptySet(), boosts.stream.shows)
        assertEquals(200, boosts.streamed)
    }

    private fun streaming(test: suspend kotlinx.coroutines.test.TestScope.(World, Boosts) -> Unit) = runTest {
        kotlinx.coroutines.Dispatchers.setMain(kotlinx.coroutines.test.StandardTestDispatcher(testScheduler))
        try { val world = World(); test(world, ready(world)) } finally { kotlinx.coroutines.Dispatchers.resetMain() }
    }

    @Test fun refusesWhatItCannotUse() = runTest {
        for (bad in listOf("", "https://example.com", "nostr+walletconnect://abc?relay=wss://r&secret=${phone.hex()}", link.replace("wss", "ws")))
            assertFailsWith<WalletProblem>(bad) { WalletAddress(bad) }
        val world = World(encryption = "nip04")
        assertFailsWith<WalletProblem> { ready(world) }
        world.encryption = "nip44_v2"; world.can = "get_balance"
        assertFailsWith<WalletProblem> { ready(world) }
        assertNull(world.held["me/wallet"])
    }

    @Test fun sharesAddUp() {
        fun sums(sats: Long, vararg who: ValueRecipient) = split(sats, who.toList()).map { it.first.name to it.second }
        assertEquals(listOf("a" to 33L, "b" to 67L), sums(100, to("a", 1), to("b", 2)))
        assertEquals(listOf("a" to 95L, "fee" to 5L), sums(100, to("a", 100), to("fee", 5, fee = true)))
        // One sat can't be shared, and nobody is asked to take nothing.
        assertEquals(listOf("b" to 1L), sums(1, to("a", 1), to("b", 99), to("none", 0)))
        assertEquals(100, split(100, List(7) { to("$it", 1) }).sumOf { it.second })
        assertEquals(emptyList(), sums(100, to("a", 60, fee = true), to("b", 60, fee = true)))
    }

    @Test fun readsAnInvoicesSum() {
        assertEquals(250_000_000, invoiceMsats("lnbc2500u1pvjluez"))
        assertEquals(2_000_000_000, invoiceMsats("LNBC20m1pvjluez"))
        assertEquals(1, invoiceMsats("lnbc10p1x"))
        assertNull(invoiceMsats("lnbc1pvjluez"), "no sum")
        assertNull(invoiceMsats("lnbcrt100n1x"), "a test network")
    }
}
