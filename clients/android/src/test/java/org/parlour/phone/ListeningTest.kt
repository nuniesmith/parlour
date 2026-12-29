package org.parlour.phone

import Boosts
import Purse
import Relay
import NostrEvent
import Sealed
import android.graphics.Bitmap
import android.graphics.Canvas
import android.view.KeyEvent
import androidx.activity.ComponentActivity
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.*
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.core.view.drawToBitmap
import androidx.media3.common.Player
import kotlinx.serialization.json.*
import okhttp3.*
import okhttp3.ResponseBody.Companion.toResponseBody
import org.junit.After
import org.junit.Assert.*
import org.junit.Assume.assumeFalse
import org.junit.Assume.assumeTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import java.io.ByteArrayOutputStream
import java.io.File
import java.util.concurrent.CopyOnWriteArrayList

/** The real screens, player rules and media session over a stand-in decoder. */
@androidx.annotation.OptIn(androidx.media3.common.util.UnstableApi::class)
@OptIn(ExperimentalTestApi::class, kotlinx.coroutines.ExperimentalCoroutinesApi::class, androidx.compose.ui.ExperimentalComposeUiApi::class)
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34], qualifiers = "w390dp-h820dp-xhdpi")
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class ListeningTest {
    @get:Rule val ui = createAndroidComposeRule<ComponentActivity>(kotlinx.coroutines.test.StandardTestDispatcher())

    /** The newest one: closing a book releases its decoder. */
    private var decoder = Screenless()
    private val listening by lazy { Listening(RuntimeEnvironment.getApplication()) { Screenless().also { decoder = it } } }
    /** Everything but reads, in the order the server got it. */
    private val writes = CopyOnWriteArrayList<String>()
    private val reads = CopyOnWriteArrayList<String>()
    private var bookmarks = "[]"
    /** The profile the server has this sign-in on. */
    private var who = "p"
    /** The profile each kind of write last named, and what was asked in nobody's name. */
    private val named = java.util.concurrent.ConcurrentHashMap<String, String>()
    private val unnamed = CopyOnWriteArrayList<String>()
    /** How long the server takes to save a place. */
    private var slow = 0L

    /** The server's playlists: entry id to the book, episode or song it holds. */
    private class Kept(val id: String, val library: String, var name: String, var description: String = "", val entries: MutableList<Pair<String, String>> = mutableListOf())
    private val kept = CopyOnWriteArrayList<Kept>()
    private var collections = "[]"
    /** Whether the server has a music library too. */
    private var musical = false
    /** What the phone told the server it paid. */
    private var paid = ""
    /** One request to refuse, as "METHOD path", and the status it gets. */
    private var refusal: Pair<String, Int>? = null

    private val picture = ByteArrayOutputStream().also { out ->
        Bitmap.createBitmap(300, 300, Bitmap.Config.ARGB_8888).also { Canvas(it).drawColor(0xff2e5a7a.toInt()) }.compress(Bitmap.CompressFormat.PNG, 100, out)
    }.toByteArray()

    // Two files of 60 s; chapters at 0, 40 and 80 s.
    private fun book(id: String, title: String, at: Long) = """{"id":"$id","library_id":"b","title":"$title","authors":["Mara Finch"],"author_refs":[{"id":"a","name":"Mara Finch"}],"narrators":["Ivo Kerr"],
        "series":[{"id":"s","name":"The Coast","sequence":${if (id == "t") "\"1.5\"" else "null"}}],"has_cover":true,
        "duration_ms":120000,"overview":"A keeper’s log.","progress":{"position_ms":$at,"finished":false},
        "tracks":[{"index":0,"start_ms":0,"duration_ms":60000,"stream_url":"/api/v1/$id/one"},{"index":1,"start_ms":60000,"duration_ms":60000,"stream_url":"/api/v1/$id/two"}],
        "chapters":[{"title":"Ebb","start_ms":0,"end_ms":40000},{"title":"Slack","start_ms":40000,"end_ms":80000},{"title":"Flood","start_ms":80000,"end_ms":120000}]}"""
    private val tidewater = book("t", "Tidewater", 70_000)
    private val harbour = book("h", "Harbour Lights", 0)

    private fun episode(id: String, title: String, more: String) = """{"id":"$id","podcast_id":"c","show_title":"Calm Show","library_id":"o","title":"$title","downloaded":false,
        "artwork_url":"/api/v1/podcasts/c/artwork","stream_url":"/api/v1/podcast-episodes/$id/stream?token=x","published_at":"2026-12-20T00:00:00Z",$more}"""
    private val cut = episode("e1", "The longer cut", """"delivery":"enclosure","can_download":true,"length_ms":60000,"progress":{"position_ms":20000,"finished":false},
        "description":"<p>From the publisher.</p><p>See <a href=\"https://calm.example.test/\">our site</a>.</p><script>alert(1)</script>","funding":[{"url":"https://www.tips.example.test/calm","text":"Buy Ann a tea"}],"people":[{"name":"Ann Field","role":"host"},{"name":"Bo Reed","role":"guest, editor"}],
        "transcripts":[{"id":"es","language":"es","ready":true,"timed":false},{"id":"en","language":"en-GB","ready":true,"timed":true},{"id":"fr","language":"fr","ready":false,"timed":false}]""")
    private val unknown = episode("e2", "No length given", """"delivery":"enclosure","progress":{"position_ms":0,"finished":false}""")
    private val calm = """{"id":"c","title":"Calm Show","author":"Ann Field","artwork_url":"/api/v1/podcasts/c/artwork","episode_count":2,"finished_count":0,"in_progress_count":1,"description":"Long talks.",
        "value":{"type":"lightning","method":"keysend","suggested":null,"recipients":[{"name":"Ann Field","type":"node","address":"02ab","split":90,"fee":false},{"name":"Bo","type":"node","address":"02cd","split":10,"fee":false}]}}"""

    private fun song(id: String, title: String, disc: Int, number: Int, artists: String = """{"id":"a","name":"Mara Finch"}""") = """{"id":"$id","library_id":"m","album_id":"al","album":"Tidewater Songs","title":"$title","artists":[$artists],
        "disc":$disc,"number":$number,"has_cover":true,"is_favorite":false,"file_id":"f$id","duration_ms":60000,"stream_url":"/api/v1/stream/$id","gain_db":-20.0,"album_gain_db":-6.0,"plan":{"action":"DirectPlay"}}"""
    private val songs = listOf(song("w", "Low Water", 1, 1), song("k", "Kelp", 1, 2, """{"id":"a","name":"Mara Finch"},{"id":"i","name":"Ivo Kerr"}"""), song("u", "Undertow", 2, 1))
    private fun album(more: String = "") = """{"id":"al","library_id":"m","title":"Tidewater Songs","artists":[{"id":"a","name":"Mara Finch"}],"year":2021,"genres":["Folk"],"has_cover":true,"track_count":3,"duration_ms":180000,"is_favorite":false$more}"""

    /** Thirteen passages, five seconds each but the last. */
    private val spoken = """{"passages":[${(0..12).joinToString(",") { """{"start_ms":${it * 5000},"speaker":"${if (it < 7) "Ann" else "Bo"}","text":"Passage $it is about the lamp, and about who lit it."}""" }}]}"""

    private fun coast(more: String) = """{"id":"s","library_id":"b","name":"The Coast","cover_book_id":"t",$more}"""
    private val mara = """{"id":"a","name":"Mara Finch","book_count":2"""

    /** Six books, so one is behind "Show all"; two pages of history. */
    private fun stats() = """{"time_zone":"x","total_ms":7500000,"sessions":31,"days_listened":3,"today_ms":0,
        "days":[{"date":"${java.time.LocalDate.now().minusDays(1)}","listened_ms":3600000},{"date":"2020-01-01","listened_ms":60000}],
        "books":[${(1..6).joinToString(",") { """{"item_id":"${if (it == 6) "t" else "k$it"}","title":"Heard $it","listened_ms":${(7 - it) * 60_000},"sessions":$it,"last_listened_at":"2026-12-23T03:30:00.123456Z"}""" }}],
        "shows":[{"podcast_id":"c","title":"Calm Show","listened_ms":60000,"episodes":1,"last_listened_at":"2026-12-20T12:00:00Z"}]}"""
    private fun session(id: String, more: String) = """{"id":"$id","started_at":"2026-12-23T03:30:00.123456Z","start_position_ms":0,"position_ms":60000,"duration_ms":120000,"listened_ms":55900,"client_name":"Parlour Web",$more}"""

    private val kinds = mapOf("b" to ("audiobooks" to "book"), "o" to ("podcasts" to "episode"), "m" to ("music" to "track"))

    private fun Kept.json(detail: Boolean, asked: String?) = buildJsonObject {
        put("id", id); put("library_id", library); put("library_kind", kinds.getValue(library).first)
        put("name", name); if (description.isNotEmpty()) put("description", description)
        put("item_count", entries.size); put("duration_ms", entries.size * 120_000L); putJsonArray("covers") { }
        asked?.let { put("contains", entries.any { (_, title) -> title == it }) }
        if (detail) putJsonArray("items") { entries.forEach { (entry, title) -> addJsonObject {
            put("id", entry); put(kinds.getValue(library).second, Json.parseToJsonElement(mapOf("t" to tidewater, "h" to harbour, "e1" to cut, "e2" to unknown, "w" to songs[0], "k" to songs[1], "u" to songs[2]).getValue(title)))
        } } }
    }

    private fun playlists(request: Request, path: String, sent: JsonObject?): String {
        val parts = path.split("/")
        val one = parts.getOrNull(1)?.let { id -> kept.single { it.id == id } }
        val title = sent?.let { it["item_id"] ?: it["episode_id"] ?: it["album_id"] }?.jsonPrimitive?.content
        when {
            one == null && request.method == "POST" -> return Kept("l${kept.size + 1}", sent!!["library_id"]!!.jsonPrimitive.content, sent["name"]!!.jsonPrimitive.content).also { kept += it }.json(false, null).toString()
            one == null -> return buildJsonArray { kept.filter { it.library == request.url.queryParameter("library_id") }
                .forEach { add(it.json(false, request.url.queryParameter("item_id") ?: request.url.queryParameter("episode_id"))) } }.toString()
            request.method == "PATCH" -> { one.name = sent!!["name"]!!.jsonPrimitive.content; one.description = sent["description"]!!.jsonPrimitive.content }
            request.method == "POST" && title == "al" -> listOf("w", "k", "u").filter { id -> one.entries.none { it.second == id } }.forEach { one.entries += "n${one.entries.size}" to it }
            request.method == "POST" -> one.entries += "n${one.entries.size}" to title!!
            request.method == "PUT" -> { val order = sent!!["items"]!!.jsonArray.map { it.jsonPrimitive.content }; one.entries.sortBy { order.indexOf(it.first) } }
            request.method == "DELETE" && parts.size == 4 -> { one.entries.removeIf { it.first == parts[3] }; if (one.entries.isEmpty()) kept -= one
                return """{"playlist_deleted":${one.entries.isEmpty()}}""" }
            request.method == "DELETE" -> kept -= one
        }
        return one!!.json(true, null).toString()
    }

    private fun answer(request: Request): String {
        val path = request.url.encodedPath.substringAfter("/api/v1/")
        val sent = request.body?.let { okio.Buffer().also(it::writeTo).readUtf8() }?.takeIf { it.isNotEmpty() }?.let { Json.parseToJsonElement(it).jsonObject }
        if (request.method != "GET") {
            if (path == "audiobooks/t/progress") Thread.sleep(slow)
            writes += listOfNotNull(request.method, path, sent?.get("position_ms"), sent?.get("finished"), sent?.get("title"), sent?.get("client_name"),
                sent?.get("name"), sent?.get("description"), sent?.get("item_id"), sent?.get("episode_id"), sent?.get("album_id"), sent?.get("items")).joinToString(" ")
        } else reads += path + request.url.encodedQuery?.let { "?$it" }.orEmpty()
        return when {
            path == "server/identity" -> """{"server_id":"test"}"""
            path == "profiles" -> """[{"id":"p","name":"Alex","has_pin":false},{"id":"q","name":"Sam","has_pin":false}]"""
            path == "auth/me" -> """{"active_profile":{"id":"$who","name":"${if (who == "p") "Alex" else "Sam"}","has_pin":false}}"""
            path.endsWith("/select") -> "{}".also { who = path.split('/')[1] }
            path == "feedback" -> "{}"
            path.startsWith("recommendations") || path.startsWith("requests") -> "[]"
            path == "home" -> """{"libraries":[${if (musical) """{"name":"Music","id":"m","kind":"music"},""" else ""}{"name":"Audiobooks","id":"b","kind":"audiobooks"},{"name":"Podcasts","id":"o","kind":"podcasts"}]}"""
            path == "music/albums" -> "[${album()}]"
            path == "music/albums/al" -> album(""","tracks":${songs}""")
            path == "music/artists/i" -> """{"id":"i","name":"Ivo Kerr","albums":[],"appears_on":[${album()}]}"""
            path == "music/genres" -> """[{"name":"Folk","album_count":1}]"""
            path == "music/tracks" -> songs.toString()
            path == "music/tracks/k/lyrics" -> """{"passages":[]}"""
            path.endsWith("/lyrics") -> """{"passages":[{"start_ms":0,"text":""},{"start_ms":20000,"text":"The tide went out"},{"start_ms":40000,"text":"And left the boats"}]}"""
            path.endsWith("/mark") -> """{"is_favorite":${sent!!["favorite"]},"played":false,"position_ms":0,"play_count":0}"""
            path == "audiobooks/home" -> """{"continue_listening":[$tidewater],"recently_added":[$harbour],"continue_series":[{"book":$harbour,"series_name":"The Coast","series_id":"s"}],
                "recent_series":[${coast(""""book_count":2""")}],"newest_authors":[$mara}]}"""
            path == "audiobooks" -> if (request.url.queryParameter("q") == "zzz") "[]" else "[$harbour,$tidewater]"
            path == "podcasts" -> """[$calm,{"id":"d","title":"Finished Tales","episode_count":3,"finished_count":3}]"""
            path == "podcasts/c" -> calm.dropLast(1) + ""","episodes":[$cut,$unknown]}"""
            path == "podcast-episodes/e1" -> cut
            path == "podcast-episodes/e2" -> unknown
            path == "podcast-episodes/e1/chapters" -> """{"chapters":[{"title":"Hello","start_ms":0},{"title":"Letters","start_ms":30000}]}"""
            path.startsWith("playlists") -> playlists(request, path, sent)
            path == "series" -> if (request.url.queryParameter("q") == "zzz") "[]" else "[${coast(""""book_count":2,"finished_count":1""")}]"
            path == "series/s" -> coast(""""book_count":2,"finished_count":1,"books":[$tidewater,$harbour]""")
            path == "authors" -> "[$mara}]"
            path == "authors/a" -> mara + ""","series":[${coast(""""book_count":2""")}],"books":[$harbour,$tidewater]}"""
            path == "listening/stats" -> stats()
            path == "listening/sessions" -> if (request.url.queryParameter("before") == null)
                """{"sessions":[${session("s1", """"episode_id":"e1","show_title":"Calm Show","title":"The longer cut","live":true""")}],"next_before":"2026-12-20T10:00:00+00:00"}"""
                else """{"sessions":[${session("s2", """"item_id":"t","title":"Tidewater","live":false""")}],"next_before":null}"""
            path == "collections" -> collections
            path == "collections/k" -> """{"id":"k","name":"Sea stories","description":"Salt and fog.","book_count":2,"covers":[],"books":[$tidewater,$harbour]}"""
            path == "podcast-transcripts/en" -> spoken
            path == "podcast-transcripts/es" -> """{"passages":[{"text":"El faro."}]}"""
            path == "podcasts/transcript-search" -> if (request.url.queryParameter("q") != "who lit") "[]" else
                """[{"episode_id":"e1","show_title":"Calm Show","artwork_url":null,"title":"The longer cut","transcript_id":"en","passage":7,"start_ms":35000,"speaker":"Bo","mentions":13,"snippet":[{"text":"who","hit":true},{"text":" ","hit":false},{"text":"lit","hit":true},{"text":" it.","hit":false}]}]"""
            path == "search" -> if (request.url.queryParameter("q") != "calm") """{"items":[]}""" else """{"items":[],"podcasts":[{"id":"c","title":"Calm Show","author":"Ann Field"}]}"""
            path == "audiobooks/t" -> tidewater
            path == "audiobooks/h" -> harbour
            path.endsWith("/bookmarks") -> if (request.method == "POST") "{}".also { bookmarks = """[{"id":"m","position_ms":${sent!!["position_ms"]},"title":${sent["title"]},"created_at":"2026-12-23T00:00:00Z"}]""" } else bookmarks
            path.endsWith("/progress") && request.method == "PUT" -> """{"position_ms":${sent!!["position_ms"] ?: 0},"finished":${sent["finished"] ?: false}}"""
            path == "value/payments" -> if (request.method == "GET") """{"payments":[$paid],"total_sats":4500,"month_sats":900}""" else "{}".also { paid = sent.toString().dropLast(1) + ""","updated_at":"x"}""" }
            path.startsWith("playback/") -> """{"session_id":"s"}"""
            else -> "{}"
        }
    }

    private fun start(admin: Boolean = false) {
        androidx.test.platform.app.InstrumentationRegistry.getInstrumentation().setInTouchMode(!isTv)
        val client = OkHttpClient.Builder().addInterceptor(noPhone).addInterceptor { chain ->
            val asked = chain.request().run { "$method ${url.encodedPath.substringAfter("/api/v1/")}" }
            val profile = chain.request().header("X-Parlour-Profile")
            val open = listOf("server/", "profiles", "auth/").any { it in asked }
            if (profile != null) named[asked] = profile else if (!open) unnamed += asked
            // As the real one does: what plays keeps its profile, and is all that may differ.
            val stray = !open && profile != who && "playback/" !in asked && !asked.endsWith("/progress")
            val refused = refusal?.takeIf { it.first == asked }?.second ?: 412.takeIf { stray }
            val body = if (refused != null) "{}".toResponseBody() else if ("artwork" in asked) picture.toResponseBody() else answer(chain.request()).toResponseBody()
            Response.Builder().request(chain.request()).protocol(Protocol.HTTP_1_1).code(refused ?: 200).message("").body(body).build()
        }.build()
        val store = RuntimeEnvironment.getApplication().getSharedPreferences("listening", 0)
        store.edit().putString("https://home.example.com", """{"identity":{"server_id":"test"},"addresses":{},"token":"t","admin":$admin}""").commit()
        ui.setContent {
            val input = androidx.compose.ui.platform.LocalInputModeManager.current
            LaunchedEffect(Unit) { if (isTv) input.requestInputMode(androidx.compose.ui.input.InputMode.Keyboard) }
            ParlourPhone(Accounts(store, client), listening, purse)
        }
        click("home.example.com")
        click("Alex")
        shown("Audiobooks")
    }

    private var purse: Purse? = null

    /** A wallet, its relay, and the phone's storage. Pays Ann, and has nothing left for Bo. */
    private class Pretend(private val held: MutableMap<String, String> = mutableMapOf()) : Purse {
        private val key = ByteArray(32) { 7 }
        private var dice = 0
        val link = "nostr+walletconnect://${NostrEvent.key(key)}?relay=wss://relay.example.test&secret=${"09".repeat(32)}"
        val asked = CopyOnWriteArrayList<String>()
        override suspend fun fetch(address: String) = error(address)
        override fun random(size: Int) = ByteArray(size) { (++dice).toByte() }
        override fun now() = 1_798_160_000L
        override fun load(name: String) = held[name]
        override fun store(name: String, text: String?): Boolean { if (text == null) held.remove(name) else held[name] = text; return true }
        override fun forget(prefix: String) { held.keys.removeAll { it.startsWith(prefix) } }
        override suspend fun relay(address: String) = object : Relay {
            private val out = kotlinx.coroutines.channels.Channel<String>(kotlinx.coroutines.channels.Channel.UNLIMITED)
            private fun say(kind: Int, tags: List<List<String>>, text: String) { out.trySend(buildJsonArray { add("EVENT"); add("info"); add(NostrEvent.signed(key, now(), kind, tags, text, random(32)).json) }.toString()) }
            override suspend fun next() = out.receive()
            override fun close() {}
            override suspend fun send(text: String) {
                val message = Json.parseToJsonElement(text).jsonArray
                if (message[1].toString() == "\"info\"") say(13194, listOf(listOf("encryption", "nip44_v2")), "pay_keysend")
                if (message[0].toString() != "\"EVENT\"") return
                val request = NostrEvent.read(message[1], NostrEvent.key(ByteArray(32) { 9 }))!!
                val seal = Sealed(key, request.author)
                val wanted = Json.parseToJsonElement(seal.open(request.content)).jsonObject.getValue("params").jsonObject
                asked += "${wanted["pubkey"]} ${wanted["amount"]}"
                say(23195, listOf(listOf("e", request.id)), seal.seal(if ("ab" in asked.last()) """{"result":{"preimage":"00"}}""" else """{"error":{"code":"INSUFFICIENT_BALANCE","message":""}}""", random(32)))
            }
        }
    }

    @Test fun aBoostIsConfirmedPaidAndKept() {
        assumeFalse(isTv)
        // The app keeps one for each profile, also from the tests before this one.
        val wallet = Pretend().also { purse = it; Boosts.forget(it, "test") }
        start()
        click("Podcasts")
        click("Calm Show")
        click("Boost this show")
        ui.onNode(hasSetTextAction()).performTextInput("https://example.com")
        click("Connect")
        shown("That isn't a wallet address. It starts with nostr+walletconnect://")
        ui.onNode(hasSetTextAction()).performTextInput(wallet.link)
        ui.onAllNodesWithText(wallet.link).assertCountEquals(0)
        click("Connect")
        shown("Sats")
        ui.onAllNodes(hasSetTextAction()).onFirst().performTextReplacement("900")
        shown("810 sats")
        click("Boost")
        shown("Send 900 sats now? It can't be taken back. Your wallet may add a network fee.")
        picture("boost-confirm")
        assertEquals(emptyList<String>(), wallet.asked)
        click("Send")
        shown("Sent 810 sats of 900 sats")
        shown("Not paid. Your wallet doesn't hold enough.")
        picture("boost-sent")
        assertEquals(listOf("\"02ab\" 810000", "\"02cd\" 90000"), wallet.asked)
        click("What you've sent")
        shown("900 sats this month · 4,500 sats in all")
        shown("2026-12-25 · 1 not paid")
        // Another profile has its own wallet, or none.
        repeat(4) { back() }
        profiles()
        click("Sam")
        click("Podcasts")
        click("Calm Show")
        click("Boost this show")
        shown("Connect your wallet")
    }

    @Test fun aTelevisionOffersNoBoost() {
        assumeTrue(isTv)
        start()
        click("Podcasts")
        click("Calm Show")
        shown("The longer cut")
        ui.onAllNodesWithText("Boost this show").assertCountEquals(0)
    }

    @After fun quiet() {
        ui.runOnIdle { listening.close() }
        assertEquals("asked in nobody's name", emptyList<String>(), unnamed.toList())
    }

    private fun until(what: String, check: () -> Boolean) = try { ui.waitUntil(10_000) { ui.waitForIdle(); check() } }
        catch (e: ComposeTimeoutException) { throw AssertionError("$what: $writes $reads", e) }
    private fun shown(text: String) = until("no “$text”") { ui.onAllNodesWithText(text).fetchSemanticsNodes().isNotEmpty() }
    private fun click(text: String) { shown(text); ui.onAllNodesWithText(text).onFirst().performSemanticsAction(SemanticsActions.OnClick) }
    private fun profiles() { if (isTv) click("Profiles") else { click("Settings"); click("Switch profile") } }
    private fun focused(text: String) = until("“$text” has no focus") {
        ui.onAllNodes(isFocused() and (hasText(text) or hasAnyDescendant(hasText(text)))).fetchSemanticsNodes().isNotEmpty()
    }
    private fun press(vararg codes: Int) = codes.forEach { code ->
        ui.runOnIdle { for (action in listOf(KeyEvent.ACTION_DOWN, KeyEvent.ACTION_UP)) ui.activity.dispatchKeyEvent(KeyEvent(action, code)) }
        ui.waitForIdle()
    }
    private fun back() = ui.runOnIdle { ui.activity.onBackPressedDispatcher.onBackPressed() }
    private fun wrote(write: String) = until("no write “$write”") { write in writes }
    private fun picture(name: String) {
        repeat(5) { ui.waitForIdle(); Thread.sleep(50); ui.mainClock.advanceTimeByFrame() }
        val image = ui.runOnIdle { ui.activity.window.decorView.drawToBitmap() }
        File("build/$name-${BuildConfig.FLAVOR}.png").outputStream().use { image.compress(Bitmap.CompressFormat.PNG, 100, it) }
    }
    private fun dialogPicture(name: String) {
        val image = ui.runOnIdle { org.robolectric.shadows.ShadowDialog.getLatestDialog().window!!.decorView.drawToBitmap() }
        File("build/$name-${BuildConfig.FLAVOR}.png").outputStream().use { image.compress(Bitmap.CompressFormat.PNG, 100, it) }
    }
    private fun loaded(url: String, at: Long) = until("not loaded: ${decoder.opened.map { it.localConfiguration?.uri }}") {
        ui.runOnIdle { decoder.opened.lastOrNull()?.localConfiguration?.uri.toString() == "https://home.example.com$url" && decoder.currentPosition == at && decoder.playWhenReady }
    }

    @Test fun aBookResumesInItsSecondFileAndSavesOnPause() {
        start()
        shown("Continue listening")
        shown("The Coast")
        picture("listen-home")
        click("Tidewater")
        click("Resume at 1:10")
        loaded("/api/v1/t/two", 10_000)
        assertTrue("$reads", "audiobooks/t?client=android" in reads)
        wrote("""POST playback/start 70000 "Parlour Android" "t"""")
        shown("Slack")
        picture("listen-book")
        heardTo(12_000)
        click("Pause")
        wrote("PUT audiobooks/t/progress 72000")
        click("+30 s")
        wrote("PUT audiobooks/t/progress 102000")
        ui.runOnIdle { listening.close() }
        shown("Resume at 1:42")
        click("Resume at 1:42")
        loaded("/api/v1/t/two", 42_000)
        // A chapter in the other file.
        ui.onAllNodes(hasScrollToNodeAction()).onFirst().performScrollToIndex(5)
        picture("listen-chapters")
        click("Ebb")
        loaded("/api/v1/t/one", 0)
        // The first file ends: the second goes on without a tap.
        ui.runOnIdle { decoder.move(60_000, ended = true) }
        loaded("/api/v1/t/two", 0)
    }

    @Test fun theLockScreenWorksInTheChapterAndTheServiceRuns() {
        start()
        click("Tidewater")
        click("Resume at 1:10")
        loaded("/api/v1/t/two", 10_000)
        assertEquals(ListeningService::class.java.name, shadowOf(RuntimeEnvironment.getApplication()).nextStartedService.component!!.className)
        val service = Robolectric.buildService(ListeningService::class.java).create()
        val remote = service.get().sessions.single().player
        until("not shown") { ui.runOnIdle { remote.isPlaying } }
        ui.runOnIdle {
            assertEquals("Slack", remote.mediaMetadata.title.toString())
            assertEquals("Tidewater", remote.mediaMetadata.albumTitle.toString())
            assertEquals(40_000, remote.duration)
            assertTrue("${remote.currentPosition}", remote.currentPosition in 30_000..31_000)
        }
        until("no cover") { ui.runOnIdle { remote.mediaMetadata.artworkData?.size == picture.size } }
        // Back 30 s leaves this file, though the chapter began in the one before.
        ui.runOnIdle { remote.seekBack() }
        loaded("/api/v1/t/one", 40_000)
        ui.runOnIdle { remote.seekTo(5_000) }
        loaded("/api/v1/t/one", 45_000)
        ui.runOnIdle { remote.pause() }
        until("still playing") { ui.runOnIdle { !decoder.playWhenReady && !remote.isPlaying } }
        ui.runOnIdle { remote.play() }
        until("not playing") { ui.runOnIdle { decoder.playWhenReady } }
        ui.runOnIdle { listening.rest() }
        ui.runOnIdle { assertFalse(decoder.playWhenReady); assertTrue(service.get().sessions.isEmpty()) }
    }

    @Test fun anotherProfileNeverGetsThisOnesPlace() {
        start()
        click("Tidewater")
        click("Resume at 1:10")
        loaded("/api/v1/t/two", 10_000)
        wrote("""POST playback/start 70000 "Parlour Android" "t"""")
        heardTo(12_000)
        back()
        shown("48 s left")
        picture("listen-mini")
        // The same profile keeps its book.
        profiles()
        click("Alex")
        shown("Audiobooks")
        ui.runOnIdle { assertNotNull(listening.player); assertTrue(decoder.playWhenReady) }
        slow = 500
        profiles()
        click("Sam")
        // The last place gets there after the switch, and is still Alex's.
        wrote("""POST playback/stopped 72000 "t"""")
        assertTrue("$writes", writes.indexOf("PUT audiobooks/t/progress 72000") > writes.indexOf("POST profiles/q/select"))
        assertEquals(listOf("p", "p", "q"), listOf("PUT audiobooks/t/progress", "POST playback/stopped", "GET home").map { named[it] })
        ui.runOnIdle { assertNull(listening.player) }
    }

    @Test fun aSwitchThatFailsMixesNobodysPages() {
        start()
        // The server takes the choice, and its answer is lost. Alex's pages are still there, and ask as Alex.
        profiles()
        refusal = "POST profiles/q/select" to 500; who = "q"
        click("Sam")
        shown("Server returned 500. Check your server version and access.")
        refusal = null
        back()
        click(if (isTv) "Tidewater" else "Home")
        shown("Choose who is watching again.")
        click("Alex")
        shown("Audiobooks")
        // This time the choice works, and Home doesn't.
        profiles()
        refusal = "GET home" to 500
        click("Sam")
        shown("Server returned 500. Check your server version and access.")
        assertEquals("q", who)
        back()
        shown("home.example.com")
    }

    @Test fun booksAreSearchedMarkedAndFinished() {
        assumeFalse(isTv)
        start()
        click("Audiobooks"); click("Books")
        ui.onNode(hasSetTextAction()).performTextInput("zzz")
        shown("No book matches that search.")
        assertTrue("$reads", "audiobooks?library_id=b&sort=title&q=zzz" in reads)
        ui.onNode(hasSetTextAction()).performTextReplacement("")
        shown("Tidewater")
        picture("listen-library")
        click("Tidewater")
        shown("Resume at 1:10")
        val list = ui.onAllNodes(hasScrollToNodeAction()).onFirst()
        list.performScrollToIndex(4)
        ui.onNode(hasSetTextAction()).performTextInput("The storm")
        click("Add at 1:10")
        shown("1:10  The storm")
        wrote("""POST audiobooks/t/bookmarks 70000 "The storm"""")
        picture("listen-bookmark")
        click("Rename")
        ui.onNode(hasSetTextAction()).performTextReplacement("The gale")
        click("Save")
        wrote("""PATCH audiobooks/t/bookmarks/m "The gale"""")
        shown("Add at 1:10")
        click("Delete")
        wrote("DELETE audiobooks/t/bookmarks/m")
        list.performScrollToIndex(0)
        click("Mark as finished")
        wrote("PUT audiobooks/t/progress true")
        shown("Mark as not finished")
        shown("Play")
        click("Start over")
        wrote("DELETE audiobooks/t/progress")
        shown("Mark as finished")
        back() // A field left with the focus keeps the next test from starting.
        until("not in the library") { ui.onAllNodesWithContentDescription("Sort: Title").fetchSemanticsNodes().isNotEmpty() }
    }

    @Test fun aCoveredPageResumesFromWhereThePlayerStopped() {
        assumeFalse(isTv)
        start()
        click("Tidewater")
        click("Resume at 1:10")
        loaded("/api/v1/t/two", 10_000)
        click("Mara Finch")
        shown("The Coast · 2 books")
        heardTo(40_000)
        // Still playing: the last save is older than this.
        ui.onNodeWithContentDescription("Close the player").performClick()
        back()
        click("Resume at 1:40")
        loaded("/api/v1/t/two", 40_000)
        back()
        click("Podcasts")
        click("Calm Show")
        click("The longer cut")
        click("Resume at 0:20")
        loaded("/api/v1/podcast-episodes/e1/stream?token=x", 20_000)
        click("Calm Show")
        shown("2 episodes · 1 in progress")
        heardTo(45_000)
        ui.onNodeWithContentDescription("Close the player").performClick()
        back()
        shown("Resume at 0:45")
    }

    @Test fun speedIsKeptPerBook() {
        assumeFalse(isTv)
        start()
        click("Tidewater")
        click("Resume at 1:10")
        click("Speed 1.0×")
        click("1.5×")
        shown("Speed 1.5×")
        ui.runOnIdle { assertEquals(1.5f, decoder.playbackParameters.speed); listening.close() }
        click("Resume at 1:10")
        shown("Speed 1.5×")
        back()
        ui.onNodeWithContentDescription("Close the player").performClick()
        click("Harbour Lights")
        click("Play")
        shown("Speed 1.0×")
    }

    @Test @Config(qualifiers = "w390dp-h1200dp-xhdpi") fun anEpisodePlaysAtItsShowsSpeedAndKeepsItsOwnPlace() {
        assumeFalse(isTv)
        start()
        click("Podcasts")
        shown("2 episodes · 1 in progress")
        shown("Finished Tales")
        picture("podcast-library")
        click("Current")
        until("a finished show stays") { ui.onAllNodesWithText("Finished Tales").fetchSemanticsNodes().isEmpty() }
        click("Calm Show")
        shown("20 Dec 2026 · 40 s left")
        picture("podcast-show")
        change("No length given", "Mark as played")
        wrote("PUT podcast-episodes/e2/progress true")
        click("The longer cut")
        shown("Letters")
        assertTrue("$reads", "podcast-episodes/e1?client=android" in reads)
        shown("Download to this device") // Though the server only streams it (D140).
        assertTrue(ui.onAllNodesWithText("alert(1)", substring = true).fetchSemanticsNodes().isEmpty())
        click("Resume at 0:20")
        loaded("/api/v1/podcast-episodes/e1/stream?token=x", 20_000)
        wrote("""POST playback/start 20000 "Parlour Android" "e1"""")
        picture("podcast-episode")
        ui.onNodeWithContentDescription("Back 15 seconds").performClick()
        loaded("/api/v1/podcast-episodes/e1/stream?token=x", 5_000)
        wrote("PUT podcast-episodes/e1/progress 5000")
        click("Start over")
        wrote("DELETE podcast-episodes/e1/progress")
        loaded("/api/v1/podcast-episodes/e1/stream?token=x", 0)
        click("Speed 1.0×")
        click("1.5×")
        shown("Speed 1.5×")
        back()
        shown("No length given")
        picture("podcast-mini")
        click("No length given")
        click("Play")
        loaded("/api/v1/podcast-episodes/e2/stream?token=x", 0)
        shown("Speed 1.5×")
        // The file says how long it is; the feed didn't.
        shadowOf(android.os.Looper.getMainLooper()).idleFor(java.time.Duration.ofSeconds(1))
        shown("−1:40")
        back(); back(); back()
        click("Search")
        ui.onNode(hasSetTextAction()).performTextInput("calm")
        click("Calm Show")
        shown("The longer cut")
    }

    /** The passage with [n] is the marked one, and in sight. */
    private fun marked(n: Int) = until("passage $n isn't marked") {
        ui.onAllNodes(isSelected() and hasText("Passage $n is", substring = true).let { it or hasAnyDescendant(it) } and hasAnyAncestor(hasScrollToNodeAction())).fetchSemanticsNodes().size == 1
    }
    private fun heardTo(place: Long) = ui.runOnIdle { decoder.move(place); shadowOf(android.os.Looper.getMainLooper()).idleFor(java.time.Duration.ofSeconds(1)) }
    private fun following(on: Boolean) = until("following isn't $on") { ui.onAllNodes(hasText("Follow playback") and if (on) isSelected() else isNotSelected()).fetchSemanticsNodes().isNotEmpty() }

    @Test fun whatWasSaidIsFoundReadAndPlayed() {
        assumeFalse(isTv)
        start()
        click("Search")
        ui.onNode(hasSetTextAction()).performTextInput("nothing")
        shown("No matches for “nothing”.")
        ui.onNode(hasSetTextAction()).performTextReplacement("who lit")
        shown("Calm Show · at 0:35 · 13 mentions")
        assertTrue("$reads", "podcasts/transcript-search?q=who%20lit" in reads)
        picture("transcript-search")
        refusal = "GET podcast-transcripts/en" to 500
        click("The longer cut")
        shown("Could not load the transcript.")
        refusal = null
        click("Retry")
        marked(7)
        picture("transcript-found")
        ui.runOnIdle { assertNull("it only plays when asked", listening.player) }
        click("Play from 0:35")
        loaded("/api/v1/podcast-episodes/e1/stream?token=x", 35_000)
        marked(7)
        // The chapters came with the page under it.
        until("no chapters") { ui.runOnIdle { listening.player?.chapter?.title == "Letters" } }
        heardTo(41_000)
        marked(8)
        following(true)
        picture("transcript-playing")

        ui.onAllNodes(hasScrollToNodeAction()).onFirst().performTouchInput { swipeDown(startY = top + 20, endY = bottom - 20) }
        following(false)
        heardTo(46_000)
        ui.onNodeWithText("Passage 1 is", substring = true).assertIsDisplayed()
        click("Follow playback")
        marked(9)

        ui.onNodeWithContentDescription("Play from 0:40").performClick()
        loaded("/api/v1/podcast-episodes/e1/stream?token=x", 40_000)
        // Closing the player keeps the place that was just saved.
        click("Pause")
        wrote("PUT podcast-episodes/e1/progress 40000")
        ui.onNodeWithContentDescription("Close the player").performClick()
        shown("Resume at 0:40")
        click("Language: English (United Kingdom)")
        click("Spanish")
        shown("El faro.")
        back()
        shown("Resume at 0:40")
        ui.onNodeWithText("Buy Ann a tea  tips.example.test").assertExists()
        ui.onNodeWithText("With Ann Field (host), Bo Reed (guest, editor)").assertExists()
        picture("transcript-episode")
        click("Resume at 0:40")
        click("Transcript")
        marked(8)
        // The mini player leads back to the page under it, not to another.
        ui.onAllNodesWithText("The longer cut").onLast().performSemanticsAction(SemanticsActions.OnClick)
        shown("Start over")
        back()
        shown("Said in podcasts")
    }

    @Test @Config(qualifiers = "w960dp-h540dp-land-mdpi")
    fun theRemoteReadsAlongAndLooksAway() {
        assumeTrue(isTv)
        start()
        click("Search")
        ui.onNode(hasSetTextAction()).performTextInput("who lit")
        shown("Said in podcasts")
        picture("transcript-search")
        press(KeyEvent.KEYCODE_DPAD_DOWN)
        focused("The longer cut")
        press(KeyEvent.KEYCODE_DPAD_CENTER)
        focused("0:35")
        picture("transcript-found")
        ui.runOnIdle { assertNull(listening.player) }
        press(KeyEvent.KEYCODE_DPAD_CENTER)
        loaded("/api/v1/podcast-episodes/e1/stream?token=x", 35_000)
        // The remote goes along with what is spoken.
        heardTo(41_000)
        focused("0:40")
        following(true)
        picture("transcript-playing")
        // Stepping away stops that.
        press(KeyEvent.KEYCODE_DPAD_UP)
        focused("0:35")
        following(false)
        heardTo(46_000)
        focused("0:35")
        // Up to the first passage and past it: each one is in sight.
        for (n in 6 downTo 0) {
            press(KeyEvent.KEYCODE_DPAD_UP); ui.mainClock.advanceTimeBy(300)
            focused("0:" + (n * 5).toString().padStart(2, '0'))
            ui.onNodeWithText("Passage $n is", substring = true).assertIsDisplayed()
        }
        press(KeyEvent.KEYCODE_DPAD_UP)
        until("the remote isn't above the passages") { ui.onAllNodes(isFocused() and hasAnyAncestor(hasScrollToNodeAction())).fetchSemanticsNodes().isEmpty() }
        click("Follow playback")
        marked(9)
        following(true)
        back()
        focused("Pause")
        repeat(5) { press(KeyEvent.KEYCODE_DPAD_DOWN); ui.mainClock.advanceTimeBy(300) }
        focused("Buy Ann a tea  www.tips.example.test/calm") // A TV can't open it.
        picture("transcript-episode")
        press(KeyEvent.KEYCODE_DPAD_UP)
        focused("With Ann Field (host), Bo Reed (guest, editor)")
        press(KeyEvent.KEYCODE_DPAD_UP)
        focused("Transcript")
        press(KeyEvent.KEYCODE_DPAD_CENTER)
        focused("0:45")
        back()
        focused("Transcript")
        back()
        focused("The longer cut")
    }

    private fun gone(text: String) = until("still “$text”") { ui.onAllNodesWithText(text).fetchSemanticsNodes().isEmpty() }
    private fun field(label: String) = ui.onNode(hasSetTextAction() and hasText(label))
    private fun change(title: String, act: String) {
        until("no $title") { ui.onAllNodesWithContentDescription("More for $title").fetchSemanticsNodes().isNotEmpty() }
        ui.onNodeWithContentDescription("More for $title").performClick(); click(act)
    }

    // A narrow screen: on a wider one Robolectric never settles while any dialog shows a text field.
    @Test @Config(qualifiers = "w320dp-h820dp-xhdpi") fun anEpisodeGoesIntoPlaylistsOldAndNew() {
        assumeFalse(isTv)
        start()
        click("Podcasts")
        shown("None yet. Make one here, or from an episode. Only this profile sees them.")
        click("New playlist")
        field("Playlist name").performTextInput(" Walks ")
        click("Create")
        wrote("""POST playlists "Walks"""")
        shown("0 episodes")
        click("Calm Show")
        click("The longer cut")
        click("Add to playlist")
        click("Walks")
        wrote("""POST playlists/l1/items "e1"""")
        shown("✓ Walks")
        assertTrue("$reads", "playlists?library_id=o&episode_id=e1" in reads)
        field("New playlist").performTextInput("Later")
        refusal = "POST playlists" to 500
        click("Create")
        shown("Could not make the playlist.")
        refusal = null
        click("Create")
        wrote("""POST playlists/l2/items "e1"""")
        shown("✓ Later")
        gone("Could not make the playlist.")
        dialogPicture("lists-add")
        click("Done")
        back(); back()
        shown("Later")
        click("Walks")
        shown("1 episode · 2 min")
        shown("Calm Show · 20 Dec 2026 · 40 s left")
        click("The longer cut")
        shown("Resume at 0:20")
    }

    @Test @Config(qualifiers = "w320dp-h820dp-xhdpi") fun aPlaylistIsRenamedReorderedAndEmptied() {
        assumeFalse(isTv)
        kept += Kept("l", "b", "Evening", entries = mutableListOf("x" to "t", "y" to "h"))
        collections = """[{"id":"k","name":"Sea stories","book_count":2,"covers":[]}]"""
        start()
        click("Audiobooks"); click("Collections")
        shown("Sea stories")
        click("Sea stories")
        shown("2 books · shared with everyone who has this library")
        ui.onNodeWithText("Edit collection").assertDoesNotExist()
        picture("lists-collection")
        click("Harbour Lights")
        shown("Play")
        back(); back()
        click("Evening")
        shown("Mara Finch · 50 s left")
        shown("Mara Finch · 2 min")
        change("Tidewater", "Move down")
        wrote("""PUT playlists/l/items ["y","x"]""")
        until("not moved") { ui.onAllNodes(hasContentDescription("More for ", substring = true)).fetchSemanticsNodes().map { it.config[androidx.compose.ui.semantics.SemanticsProperties.ContentDescription].single() } == listOf("More for Harbour Lights", "More for Tidewater") }
        // Another device changed it first: say so, and show what it is now.
        refusal = "PUT playlists/l/items" to 409
        kept.single().entries += "z" to "t"
        change("Tidewater", "Move up")
        shown("That changed somewhere else. Check it and try again.")
        shown("3 books · 6 min")
        refusal = null
        kept.single().entries.removeIf { it.first == "z" }
        click("Rename")
        field("Playlist name").performTextReplacement("Night")
        field("Description").performTextInput("For the dark")
        click("Save")
        wrote("""PATCH playlists/l "Night" "For the dark"""")
        shown("For the dark")
        change("Harbour Lights", "Remove from playlist")
        wrote("DELETE playlists/l/items/y")
        gone("Harbour Lights")
        change("Tidewater", "Remove from playlist")
        shown("Remove the last one?")
        click("Cancel")
        gone("Remove the last one?")
        assertFalse("$writes", "DELETE playlists/l/items/x" in writes)
        change("Tidewater", "Remove from playlist")
        shown("Remove the last one?")
        click("Remove")
        wrote("DELETE playlists/l/items/x")
        shown("None yet. Make one here, or from a book. Only this profile sees them.")
    }

    @Test @Config(qualifiers = "w320dp-h820dp-xhdpi") fun anAdminChangesCollectionsOnTheWebsPages() {
        assumeFalse(isTv)
        collections = """[{"id":"k","name":"Sea stories","book_count":2,"covers":[]}]"""
        start(admin = true)
        fun find(view: android.view.View): android.webkit.WebView? = view as? android.webkit.WebView
            ?: (view as? android.view.ViewGroup)?.let { group -> (0 until group.childCount).firstNotNullOfOrNull { find(group.getChildAt(it)) } }
        fun opens(button: String, page: String, there: () -> Unit = {}) {
            click(button)
            shown("Server admin")
            assertEquals("https://home.example.com/$page", ui.runOnIdle { find(ui.activity.window.decorView)?.url })
            there()
            click("Done")
        }
        click("Audiobooks"); click("Collections")
        shown("Sea stories")
        opens("New collection", "library/b?view=collections")
        click("Sea stories")
        shown("Edit collection")
        picture("collections-admin")
        click("Harbour Lights")
        opens("Add to collection", "book/h")
        shown("Add to collection")
        back()
        // Deleted on the web's page: the app leaves it too.
        opens("Edit collection", "collection/k") { refusal = "GET collections/k" to 404 }
        shown("New collection")
        gone("Edit collection")
    }

    @Test fun aDeletedPlaylistLeavesItsBooks() {
        assumeFalse(isTv)
        kept += Kept("l", "b", "Evening", entries = mutableListOf("x" to "t"))
        start()
        click("Audiobooks"); click("Collections")
        shown("1 book · 2 min")
        picture("lists-books")
        click("Evening")
        shown("Mara Finch · 50 s left")
        picture("lists-playlist")
        refusal = "DELETE playlists/l" to 404
        click("Delete")
        shown("Its books stay in the library.")
        ui.onAllNodesWithText("Delete").onLast().performClick()
        shown("That is no longer on the server.")
        refusal = null
        click("Delete")
        shown("Its books stay in the library.")
        ui.onAllNodesWithText("Delete").onLast().performClick()
        wrote("DELETE playlists/l")
        gone("Evening")
        shown("Your playlists")
    }

    @Test @Config(qualifiers = "w960dp-h540dp-land-mdpi")
    fun theRemoteReordersAndEmptiesAPlaylist() {
        assumeTrue(isTv)
        kept += Kept("l", "o", "Walks", entries = mutableListOf("x" to "e1", "y" to "e2"))
        start()
        press(KeyEvent.KEYCODE_DPAD_RIGHT)
        focused("Podcasts")
        press(KeyEvent.KEYCODE_DPAD_CENTER)
        focused("All")
        shown("Walks")
        picture("lists-podcasts")
        press(KeyEvent.KEYCODE_DPAD_UP)
        focused("Walks")
        press(KeyEvent.KEYCODE_DPAD_CENTER)
        focused("The longer cut")
        picture("lists-playlist")
        press(KeyEvent.KEYCODE_DPAD_RIGHT)
        fun on(title: String) = until("the remote isn't on $title") { ui.onAllNodes(isFocused() and hasContentDescription("More for $title")).fetchSemanticsNodes().isNotEmpty() }
        on("The longer cut")
        ui.onNode(isFocused()).performSemanticsAction(SemanticsActions.OnClick)
        focused("Move down")
        ui.onNode(isFocused() and hasText("Move down")).performKeyInput { pressKey(androidx.compose.ui.input.key.Key.DirectionCenter) }
        wrote("""PUT playlists/l/items ["y","x"]""")
        // It stays with the episode it moved, to move it again.
        on("The longer cut")
        change("The longer cut", "Remove from playlist")
        wrote("DELETE playlists/l/items/x")
        gone("The longer cut")
        on("No length given")
        change("No length given", "Remove from playlist")
        shown("Remove the last one?")
        click("Remove")
        gone("Walks")
        focused("All")
    }

    @Test @Config(qualifiers = "w320dp-h900dp-mdpi")
    fun theRemoteAddsABookAndOpensACollection() {
        assumeTrue(isTv)
        kept += Kept("l", "b", "Evening")
        collections = """[{"id":"k","name":"Sea stories","book_count":2,"covers":[]}]"""
        start()
        press(KeyEvent.KEYCODE_DPAD_DOWN)
        focused("Tidewater")
        press(KeyEvent.KEYCODE_DPAD_CENTER)
        focused("Resume at 1:10")
        click("Add to playlist")
        focused("Evening")
        ui.onNode(isFocused() and hasText("Evening")).performKeyInput { pressKey(androidx.compose.ui.input.key.Key.DirectionCenter) }
        wrote("""POST playlists/l/items "t"""")
        focused("✓ Evening")
        dialogPicture("lists-add")
        click("Done")
        back()
        focused("Tidewater")
        click("Audiobooks"); click("Collections")
        click("Sea stories")
        focused("Tidewater")
        press(KeyEvent.KEYCODE_DPAD_RIGHT)
        focused("Harbour Lights")
        press(KeyEvent.KEYCODE_DPAD_CENTER)
        focused("Play")
        back()
        focused("Harbour Lights")
        back()
        focused("Sea stories")
    }

    @Test fun seriesAuthorsAndBooksLeadToEachOther() {
        assumeFalse(isTv)
        start()
        click("Audiobooks")
        click("Series")
        ui.onNode(hasSetTextAction()).performTextInput("zzz")
        shown("No series matches that search.")
        assertTrue("$reads", "series?library_id=b&q=zzz" in reads)
        ui.onNode(hasSetTextAction()).performTextReplacement("")
        shown("2 books · 1 finished")
        picture("series-library")
        click("The Coast")
        shown("Book 1.5")
        shown("2 min") // Harbour Lights has no number.
        picture("series-page")
        click("Mara Finch")
        shown("The Coast · 2 books")
        // From a library: only the author's books in it.
        assertTrue("$reads", "authors/a?library_id=b" in reads)
        picture("series-author")
        click("Tidewater")
        shown("Book 1.5 of The Coast")
        picture("series-book")
        click("Book 1.5 of The Coast")
        shown("Book 1.5")
        back(); back(); back(); back()
        shown("Collections")
        click("Authors")
        shown("2 books")
        picture("authors")
        ui.onNode(hasSetTextAction() and hasText("Author name")).assertExists()
        back()
        shown("Continue listening")
        ui.onAllNodes(hasScrollToNodeAction()).onFirst().performScrollToIndex(6)
        shown("Newest authors")
        ui.onAllNodesWithText("Mara Finch").onLast().performSemanticsAction(SemanticsActions.OnClick)
        shown("The Coast · 2 books")
        assertTrue("$reads", "authors/a" in reads)
    }

    /** Runs [test] in Toronto, where the fixtures' 03:30 UTC is the evening before. */
    private fun inToronto(test: () -> Unit) {
        val zone = java.util.TimeZone.getDefault()
        java.util.TimeZone.setDefault(java.util.TimeZone.getTimeZone("America/Toronto"))
        try { test() } finally { java.util.TimeZone.setDefault(zone) }
    }

    @Test @Config(qualifiers = "w390dp-h2400dp-xhdpi")
    fun yourListeningAddsUpInTheDevicesOwnDays() = inToronto {
        assumeFalse(isTv)
        start()
        click("Settings"); click("Your listening")
        shown("2 h 5 min")
        assertTrue("$reads", "listening/stats?tz=America%2FToronto" in reads)
        // Yesterday's hour; the day in 2020 is not among the last 14.
        shown("1 h")
        assertEquals(13, ui.onAllNodesWithText("None").fetchSemanticsNodes().size)
        shown("Heard 5")
        assertTrue(ui.onAllNodesWithText("Heard 6").fetchSemanticsNodes().isEmpty())
        assertEquals(5, ui.onAllNodesWithText("Last Dec 22, 2026", substring = true).fetchSemanticsNodes().size)
        ui.onNodeWithText("· now", substring = true).assertExists()
        shown("0:00 to 1:00 · 55 s")
        picture("heard")
        click("Load older")
        shown("Tidewater")
        assertTrue("$reads", "listening/sessions?limit=30&before=2026-12-20T10%3A00%3A00%2B00%3A00" in reads)
        gone("Load older")
        click("Calm Show · The longer cut")
        shown("Resume at 0:20")
        back()
        shown("Tidewater") // The older ones are still there.
        click("Show all 6")
        click("Heard 6")
        shown("Resume at 1:10")
    }

    @Test @Config(qualifiers = "w960dp-h540dp-land-mdpi")
    fun theRemoteReadsYourListening() = inToronto {
        assumeTrue(isTv)
        start()
        ui.onAllNodes(hasScrollToNodeAction()).onFirst().performScrollToIndex(9)
        click("Your listening")
        focused("All time")
        picture("heard")
        press(KeyEvent.KEYCODE_DPAD_DOWN)
        focused("The last 14 days")
        picture("heard-days")
        repeat(5) { press(KeyEvent.KEYCODE_DPAD_DOWN); ui.mainClock.advanceTimeBy(300) }
        focused("Heard 5")
        press(KeyEvent.KEYCODE_DPAD_DOWN)
        focused("Show all 6")
        press(KeyEvent.KEYCODE_DPAD_CENTER)
        focused("Heard 6")
        repeat(3) { press(KeyEvent.KEYCODE_DPAD_DOWN); ui.mainClock.advanceTimeBy(300) }
        focused("Load older")
        press(KeyEvent.KEYCODE_DPAD_CENTER)
        focused("Tidewater")
        picture("heard-history")
        press(KeyEvent.KEYCODE_DPAD_CENTER)
        focused("Resume at 1:10")
        back()
        focused("Tidewater")
    }

    @Test @Config(qualifiers = "w960dp-h540dp-land-mdpi")
    fun theRemoteFollowsABookToItsSeriesAndAuthor() {
        assumeTrue(isTv)
        start()
        press(KeyEvent.KEYCODE_DPAD_CENTER)
        focused("Home")
        repeat(2) { press(KeyEvent.KEYCODE_DPAD_RIGHT) }
        focused("Series")
        press(KeyEvent.KEYCODE_DPAD_CENTER)
        shown("2 books · 1 finished")
        picture("series-library")
        press(KeyEvent.KEYCODE_DPAD_DOWN, KeyEvent.KEYCODE_DPAD_DOWN)
        focused("The Coast")
        press(KeyEvent.KEYCODE_DPAD_CENTER)
        focused("Tidewater")
        picture("series-page")
        press(KeyEvent.KEYCODE_DPAD_CENTER)
        focused("Resume at 1:10")
        press(KeyEvent.KEYCODE_DPAD_UP)
        focused("Book 1.5 of The Coast")
        press(KeyEvent.KEYCODE_DPAD_UP)
        focused("Mara Finch")
        press(KeyEvent.KEYCODE_DPAD_CENTER)
        focused("The Coast · 2 books")
        picture("series-author")
        back()
        focused("Mara Finch")
        back()
        focused("Tidewater")
        back()
        focused("The Coast")
    }

    @Test fun aPublisherIsAskedOverHttpsAndOnlyOnce() {
        fun file(status: Int, to: String?) = episodeFile("https://home.example.com/api/v1/podcast-episodes/e/stream", OkHttpClient.Builder().followRedirects(false).addInterceptor { chain ->
            assertEquals("HEAD", chain.request().method)
            assertNull(chain.request().header("Authorization"))
            Response.Builder().request(chain.request()).protocol(Protocol.HTTP_1_1).code(status).message("").apply { to?.let { header("Location", it) } }.body("".toResponseBody()).build()
        }.build())
        assertEquals("https://publisher.example.test/a.mp3?k=1", file(302, "http://publisher.example.test/a.mp3?k=1"))
        assertEquals("https://publisher.example.test/a.mp3", file(302, "http://publisher.example.test:80/a.mp3"))
        assertEquals("https://publisher.example.test:8443/a.mp3", file(302, "https://publisher.example.test:8443/a.mp3"))
        assertEquals("https://home.example.com/api/v1/podcast-episodes/e/stream", file(200, null))

        val asked = mutableListOf<String>()
        val places = Whereabouts { asked += it; "https://publisher.example.test/a.mp3" }
        fun resolve(url: String) = places.resolveDataSpec(androidx.media3.datasource.DataSpec(android.net.Uri.parse(url))).uri.toString()
        repeat(2) { assertEquals("https://publisher.example.test/a.mp3", resolve("https://h/api/v1/podcast-episodes/e/stream?token=1")) }
        assertEquals("https://h/api/v1/stream/f?token=1", resolve("https://h/api/v1/stream/f?token=1"))
        assertEquals(listOf("https://h/api/v1/podcast-episodes/e/stream?token=1"), asked)
    }

    @Test fun hugeArtworkIsMadeSmaller() {
        val bytes = ByteArrayOutputStream().also { Bitmap.createBitmap(3000, 3000, Bitmap.Config.RGB_565).compress(Bitmap.CompressFormat.PNG, 100, it) }.toByteArray()
        assertEquals(750, decoded(bytes)!!.width)
        assertEquals(300, decoded(picture)!!.width)
        // A small file, but 36 MB once unpacked.
        assertTrue("${bytes.size}", bytes.size < 200_000)
        assertEquals(750, android.graphics.BitmapFactory.decodeByteArray(lighter(bytes), 0, lighter(bytes).size).width)
        assertSame(picture, lighter(picture))
    }

    @Test @Config(qualifiers = "w960dp-h540dp-land-mdpi")
    fun theRemotePlaysAnEpisodeAndReturnsToIt() {
        assumeTrue(isTv)
        start()
        focused("Audiobooks")
        press(KeyEvent.KEYCODE_DPAD_RIGHT)
        focused("Podcasts")
        press(KeyEvent.KEYCODE_DPAD_CENTER)
        focused("All")
        shown("Calm Show")
        press(KeyEvent.KEYCODE_DPAD_DOWN, KeyEvent.KEYCODE_DPAD_DOWN)
        focused("Calm Show")
        picture("podcast-library")
        press(KeyEvent.KEYCODE_DPAD_CENTER)
        focused("The longer cut")
        press(KeyEvent.KEYCODE_DPAD_DOWN)
        focused("No length given")
        press(KeyEvent.KEYCODE_DPAD_UP)
        focused("The longer cut")
        picture("podcast-show")
        press(KeyEvent.KEYCODE_DPAD_CENTER)
        focused("Resume at 0:20")
        press(KeyEvent.KEYCODE_DPAD_CENTER)
        focused("Pause")
        loaded("/api/v1/podcast-episodes/e1/stream?token=x", 20_000)
        picture("podcast-episode")
        repeat(12) { press(KeyEvent.KEYCODE_DPAD_DOWN); ui.mainClock.advanceTimeBy(300) }
        focused("Letters")
        back()
        focused("The longer cut")
        back()
        focused("Calm Show")
    }

    @Test @Config(qualifiers = "w960dp-h540dp-land-mdpi")
    fun theRemoteOpensPlaysAndScrollsABook() {
        assumeTrue(isTv)
        start()
        focused("Audiobooks")
        press(KeyEvent.KEYCODE_DPAD_DOWN)
        focused("Tidewater")
        press(KeyEvent.KEYCODE_DPAD_CENTER)
        focused("Resume at 1:10")
        press(KeyEvent.KEYCODE_DPAD_CENTER)
        focused("Pause")
        loaded("/api/v1/t/two", 10_000)
        picture("listen-book")
        press(KeyEvent.KEYCODE_DPAD_RIGHT)
        focused("+30 s")
        press(KeyEvent.KEYCODE_DPAD_CENTER)
        loaded("/api/v1/t/two", 40_000)
        repeat(14) { press(KeyEvent.KEYCODE_DPAD_DOWN); ui.mainClock.advanceTimeBy(300) }
        focused("Flood")
        picture("listen-chapters")
        // Back up past the player: the remote isn't pulled away.
        repeat(3) { press(KeyEvent.KEYCODE_DPAD_UP); ui.mainClock.advanceTimeBy(300) }
        assertEquals(0, ui.onAllNodes(isFocused() and hasText("Pause")).fetchSemanticsNodes().size)
        back()
        focused("Tidewater")
        picture("listen-home")
    }

    private fun more(title: String, act: String) {
        until("no menu for $title") { ui.onAllNodes(hasContentDescription("More for $title")).fetchSemanticsNodes().isNotEmpty() }
        ui.onNode(hasContentDescription("More for $title")).performSemanticsAction(SemanticsActions.OnClick)
        click(act)
    }

    @Test fun songsFollowEachOtherAndTheLockScreenSkipsThem() {
        assumeFalse(isTv)
        musical = true
        start()
        click("Music")
        shown("Tidewater Songs")
        picture("music-albums")
        click("Tidewater Songs")
        shown("Disc 2")
        picture("music-album")
        click("Low Water")
        loaded("/api/v1/stream/w", 0)
        wrote("""POST playback/start 0 "Parlour Android" "w"""")
        more("Undertow", "Play next")
        // The song ends by itself, and what was put next follows.
        ui.runOnIdle { decoder.move(60_000, ended = true) }
        loaded("/api/v1/stream/u", 0)
        wrote("""POST playback/stopped 100000 "w"""")
        val service = Robolectric.buildService(ListeningService::class.java).create()
        val remote = service.get().sessions.single().player
        until("not shown") { ui.runOnIdle { remote.isPlaying && remote.mediaMetadata.title.toString() == "Undertow" } }
        ui.runOnIdle {
            assertEquals("Tidewater Songs", remote.mediaMetadata.albumTitle.toString())
            assertFalse(remote.isCommandAvailable(Player.COMMAND_SEEK_FORWARD))
            remote.seekToNext()
        }
        loaded("/api/v1/stream/k", 0)
        until("no names") { ui.runOnIdle { remote.mediaMetadata.artist.toString() == "Mara Finch, Ivo Kerr" } }
        ui.runOnIdle { remote.seekTo(40_000) }
        loaded("/api/v1/stream/k", 40_000)
        until("not at 40 s") { ui.runOnIdle { listening.music!!.position >= 40_000 } }
        ui.runOnIdle { remote.seekToPrevious() }
        loaded("/api/v1/stream/k", 0)
        ui.runOnIdle { listening.music!!.seek(0); remote.seekToPrevious() }
        loaded("/api/v1/stream/u", 0)
        ui.onAllNodesWithText("Undertow").onLast().performSemanticsAction(SemanticsActions.OnClick)
        shown("Queue")
        click("♡ Like")
        shown("♥ Liked")
        wrote("POST items/u/mark")
        picture("music-playing")
        click("Lyrics")
        shown("The tide went out")
        heardTo(20_000)
        until("no line is marked") { ui.onAllNodes(isSelected() and hasText("The tide went out")).fetchSemanticsNodes().isNotEmpty() }
        picture("music-lyrics")
        click("And left the boats")
        ui.runOnIdle { assertEquals(40_000, decoder.currentPosition) }
        back()
        shown("Queue")
        // The queue's end stops it. Play starts the last song again.
        ui.runOnIdle { listening.music!!.run { jump(queue.songs.last().key) } }
        ui.runOnIdle { decoder.move(60_000, ended = true) }
        until("still on") { ui.runOnIdle { !listening.music!!.on && !remote.isPlaying } }
        click("Play")
        loaded("/api/v1/stream/u", 0)
    }

    @Test @Config(qualifiers = "w320dp-h820dp-xhdpi") fun songsGoIntoPlaylistsAndPlayOnThroughThem() {
        assumeFalse(isTv)
        musical = true
        kept += Kept("l", "m", "Evening")
        start()
        click("Music"); click("Songs")
        more("Kelp", "Add to playlist")
        click("Evening")
        wrote("""POST playlists/l/items "k"""")
        shown("✓ Evening")
        assertTrue("$reads", "playlists?library_id=m&item_id=k" in reads)
        click("Done")
        click("Albums"); click("Tidewater Songs"); click("Add to playlist")
        refusal = "POST playlists/l/items" to 409
        click("Evening")
        shown("Could not add it. Its songs may all be in there already.")
        refusal = null
        click("Evening")
        wrote("""POST playlists/l/items "al"""")
        shown("✓ Evening")
        dialogPicture("music-lists-add")
        click("Done")
        back()
        click("Playlists")
        picture("music-lists")
        click("Evening")
        shown("3 songs · 6 min")
        picture("music-playlist")
        // Kelp was added first, so it starts, and what follows is the list's order.
        click("Play")
        loaded("/api/v1/stream/k", 0)
        ui.runOnIdle { decoder.move(60_000, ended = true) }
        loaded("/api/v1/stream/w", 0)
        more("Undertow", "Move up")
        wrote("""PUT playlists/l/items ["n0","n2","n1"]""")
        more("Kelp", "Remove from playlist")
        wrote("DELETE playlists/l/items/n0")
        shown("2 songs · 4 min")
        ui.onAllNodesWithText("Undertow").onFirst().performSemanticsAction(SemanticsActions.OnClick)
        loaded("/api/v1/stream/u", 0)
        ui.runOnIdle { assertEquals(listOf("u", "w"), listening.music!!.queue.songs.map { it.song.id }) }
    }

    @Test @Config(qualifiers = "w960dp-h540dp-land-mdpi")
    fun theRemotePlaysAPlaylistAndTakesASongOut() {
        assumeTrue(isTv)
        musical = true
        kept += Kept("l", "m", "Evening", entries = mutableListOf("x" to "k", "y" to "w", "z" to "u"))
        start()
        focused("Music")
        press(KeyEvent.KEYCODE_DPAD_CENTER)
        focused("Albums")
        click("Playlists")
        picture("music-lists")
        shown("Evening")
        ui.onAllNodesWithText("Evening", useUnmergedTree = false).onFirst().performSemanticsAction(SemanticsActions.RequestFocus)
        press(KeyEvent.KEYCODE_DPAD_CENTER)
        focused("Play")
        press(KeyEvent.KEYCODE_DPAD_CENTER)
        loaded("/api/v1/stream/k", 0)
        press(KeyEvent.KEYCODE_DPAD_DOWN)
        focused("Kelp")
        press(KeyEvent.KEYCODE_DPAD_DOWN)
        focused("Low Water")
        picture("music-playlist")
        more("Low Water", "Remove from playlist")
        wrote("DELETE playlists/l/items/y")
        until("the remote isn't on Undertow") { ui.onAllNodes(isFocused() and hasContentDescription("More for Undertow")).fetchSemanticsNodes().isNotEmpty() }
        back()
        focused("Evening")
    }

    @Test fun aBookTakesThePlaceOfMusicAndAProfileLeavesIt() {
        assumeFalse(isTv)
        musical = true
        start()
        click("Music")
        click("Songs")
        more("Kelp", "Go to Ivo Kerr")
        shown("Appears on")
        picture("music-artist")
        back()
        click("Shuffle")
        until("no music") { ui.runOnIdle { listening.music?.playing == true } }
        assertTrue("$reads", "music/tracks?library_id=m&sort=random&limit=100&offset=0&client=android" in reads)
        ui.onAllNodesWithText("Pause").onFirst().assertExists()
        ui.runOnIdle { assertEquals("songs of one album in a row", 0.5f, decoder.volume, 0.01f) }
        back()
        click("Tidewater")
        click("Resume at 1:10")
        loaded("/api/v1/t/two", 10_000)
        ui.runOnIdle { assertNull(listening.music); assertEquals("a book isn't turned down", 1f, decoder.volume) }
        back()
        click("Music"); click("Songs"); click("Low Water")
        loaded("/api/v1/stream/w", 0)
        ui.runOnIdle { assertNull(listening.player); listening.rest(); assertFalse(decoder.playWhenReady) }
        profiles()
        click("Sam")
        wrote("POST profiles/q/select")
        ui.runOnIdle { assertNull(listening.music) }
    }

    @Test @Config(qualifiers = "w960dp-h540dp-land-mdpi")
    fun theRemotePlaysAnAlbumAndItsQueue() {
        assumeTrue(isTv)
        musical = true
        start()
        focused("Music")
        press(KeyEvent.KEYCODE_DPAD_CENTER)
        focused("Albums")
        shown("Tidewater Songs")
        picture("music-albums")
        click("Tidewater Songs")
        focused("Play")
        picture("music-album")
        press(KeyEvent.KEYCODE_DPAD_CENTER)
        loaded("/api/v1/stream/w", 0)
        focused("Pause")
        press(KeyEvent.KEYCODE_DPAD_DOWN)
        focused("Low Water")
        press(KeyEvent.KEYCODE_DPAD_DOWN)
        focused("Kelp")
        press(KeyEvent.KEYCODE_DPAD_CENTER)
        loaded("/api/v1/stream/k", 0)
        focused("Kelp")
        // The bar at the bottom opens the player.
        ui.onAllNodesWithText("Kelp").onLast().performSemanticsAction(SemanticsActions.OnClick)
        focused("Pause")
        picture("music-playing")
        press(KeyEvent.KEYCODE_DPAD_RIGHT)
        focused("Next")
        press(KeyEvent.KEYCODE_DPAD_CENTER)
        loaded("/api/v1/stream/u", 0)
        focused("Next")
        click("Lyrics")
        focused("Follow the song")
        press(KeyEvent.KEYCODE_DPAD_DOWN); press(KeyEvent.KEYCODE_DPAD_DOWN); press(KeyEvent.KEYCODE_DPAD_DOWN)
        focused("And left the boats")
        press(KeyEvent.KEYCODE_DPAD_CENTER)
        ui.runOnIdle { assertEquals(40_000, decoder.currentPosition) }
        picture("music-lyrics")
        back()
        focused("Lyrics")
        ui.onAllNodes(hasScrollToIndexAction()).onFirst().performScrollToIndex(3)
        until("no way to remove it") { ui.onAllNodes(hasContentDescription("Remove Kelp from the queue")).fetchSemanticsNodes().isNotEmpty() }
        ui.onNode(hasContentDescription("Remove Kelp from the queue")).performSemanticsAction(SemanticsActions.RequestFocus)
        press(KeyEvent.KEYCODE_DPAD_CENTER)
        until("Kelp is still there") { ui.onAllNodes(hasContentDescription("Remove Kelp from the queue")).fetchSemanticsNodes().isEmpty() }
        until("the remote is nowhere") { ui.onAllNodes(isFocused()).fetchSemanticsNodes().isNotEmpty() }
        picture("music-queue")
        back()
        focused("Kelp")
    }
}
