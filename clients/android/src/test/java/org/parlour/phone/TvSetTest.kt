package org.parlour.phone

import Phone
import android.graphics.Bitmap
import android.provider.Settings
import android.view.KeyEvent
import androidx.activity.ComponentActivity
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.*
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.core.view.drawToBitmap
import androidx.lifecycle.Lifecycle
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import kotlinx.coroutines.withTimeoutOrNull
import kotlinx.serialization.encodeToString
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
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import parlour.api.TvOrder
import parlour.api.TvPlaying
import java.io.ByteArrayOutputStream
import java.io.File
import java.io.IOException
import java.util.concurrent.CopyOnWriteArrayList

private val Request.asks get() = url.encodedPath.endsWith("/televisions/listen")

/** For the other tests: a TV asks all the time what a phone wants of it. */
internal val noPhone = Interceptor { chain -> if (chain.request().asks) throw IOException() else chain.proceed(chain.request()) }

/** A phone as the remote of a TV (D190), each with a stand-in for the other. */
@OptIn(ExperimentalTestApi::class, kotlinx.coroutines.ExperimentalCoroutinesApi::class, androidx.compose.ui.ExperimentalComposeUiApi::class)
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34], qualifiers = "w390dp-h820dp-xhdpi")
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class TvSetTest {
    @get:Rule val ui = createAndroidComposeRule<ComponentActivity>(kotlinx.coroutines.test.StandardTestDispatcher())

    private val app = RuntimeEnvironment.getApplication()
    private val calls = CopyOnWriteArrayList<String>()
    private var decoder = Screenless()
    private val listening by lazy { Listening(app) { Screenless().also { decoder = it } } }

    // The TV's side: a phone's order, given again until the TV names it. Requests are
    // answered at once here; [aTvSaysWhatChangesAndDoesWhatItIsAsked] has the ones that wait.
    private var order: Pair<String, String>? = null
    private var given = 0
    /** What the TV said last, and how often it has asked. */
    private var said = JsonObject(emptyMap())
    private var asked = 0

    // The phone's side: the TVs that are on, as the server lists them.
    private var tvs = "[]"
    private var silent = false
    private fun tv(playing: String?) = """{"id":"t","name":"Living room","playing":$playing}"""
    private fun showing(title: String, line: String?, at: Long, more: String = "") =
        """{"title":"$title","line":${line?.let { "\"$it\"" }},"artwork":"items/f1/artwork/poster","position_ms":$at,"duration_ms":6120000,"paused":false,"loading":false,"next":true$more}"""

    private fun film(n: Int, more: String = "") = """{"id":"f$n","library_id":"m","kind":"movie","title":"Film $n","year":${1900 + n},"has_poster":true$more}"""
    private val episode = """{"id":"e2","kind":"episode","title":"Low Tide","series_id":"h","series_title":"Harbour","season_number":1,"episode_number":2,"poster_item_id":"h"}"""
    private val channel = """{"id":"c","number":"101","name":"Harbour News","now":{"id":"n","title":"Morning Tides","starts_at":"2020-01-01T00:00:00Z","ends_at":"2099-01-01T00:00:00Z"}}"""
    private val book = """{"id":"x","library_id":"b","title":"Tidewater","authors":["Mara Finch"],"duration_ms":60000,"progress":{"position_ms":0,"finished":false},
        "tracks":[{"index":0,"start_ms":0,"duration_ms":60000,"stream_url":"/api/v1/x/one"}],"chapters":[]}"""
    /** How far film 1 was watched. */
    private var watched = 0

    private fun answer(method: String, path: String, sent: String?): String = when {
        path == "server/identity" -> """{"server_id":"test"}"""
        path == "profiles" -> """[{"id":"p","name":"Alex","has_pin":false}]"""
        path == "auth/me" -> """{"active_profile":{"id":"p","name":"Alex","has_pin":false}}"""
        path.startsWith("recommendations") || path.startsWith("requests") -> "[]"
        path == "home" -> """{"libraries":[{"name":"Movies","id":"m","kind":"movies"},{"name":"Live TV","id":"t","kind":"livetv"},{"name":"Books","id":"b","kind":"audiobooks"}],"recently_added":[${film(1)},${film(2)}]}"""
        path == "livetv/on-now" -> "[$channel]"
        path == "livetv/channels/c" -> channel
        path == "livetv/channels/c/playback-info" -> """{"channel_id":"c","stream_url":"/api/v1/live/c.m3u8"}"""
        path == "audiobooks/home" -> """{"continue_listening":[$book],"recently_added":[],"continue_series":[],"recent_series":[],"newest_authors":[]}"""
        path == "audiobooks/x" -> book
        path == "playlists/pl" -> """{"id":"pl","library_kind":"videos","name":"Friday night","item_count":2,"duration_ms":1,"covers":[],"items":[{"id":"1","video":${film(1)}},{"id":"2","video":$episode}]}"""
        path.endsWith("/playback-info") -> path.split("/")[1].let { """{"item_id":"$it","file_id":"x","stream_url":"/api/v1/stream/x","stream_kind":"hls","resume_position_ms":0,"duration_ms":6120000,"subtitles":[]}""" }
        path == "items/e2" -> episode
        path.startsWith("items/f") -> film(path.substringAfter("items/f").toInt(), ""","editions":[{"file_id":"std","duration_ms":6120000,"selected":true},{"file_id":"cut","name":"Final Cut","duration_ms":7500000,"selected":false}],
            "user_state":{"played":false,"is_favorite":false,"position_ms":$watched}""")
        path == "televisions" -> tvs
        path == "televisions/t/orders" -> {
            val now = if ("\"stop\"" in sent!!) null else if ("\"tune\"" in sent) showing("101 Harbour News", "Morning Tides", 0).replace("6120000", "null").replace("\"next\":true", "\"next\":false")
                else if ("\"next\"" in sent) showing("Harbour", "S1:E2 · Low Tide", 0) else if ("\"pause\"" in sent) showing("Film 1", null, 600_000).replace("\"paused\":false", "\"paused\":true") else showing("Film 1", null, 600_000)
            tvs = "[${tv(now)}]"
            tv(now)
        }
        else -> "{}"
    }

    private val picture = ByteArrayOutputStream().also { out ->
        Bitmap.createBitmap(300, 450, Bitmap.Config.ARGB_8888).also { it.eraseColor(0xff2e5a7a.toInt()) }.compress(Bitmap.CompressFormat.PNG, 100, out)
    }.toByteArray()

    private val client = OkHttpClient.Builder().addInterceptor { chain ->
        val request = chain.request()
        val path = request.url.encodedPath.substringAfter("/api/v1/")
        val sent = request.body?.let { okio.Buffer().also(it::writeTo).readUtf8() }?.takeIf { it.isNotEmpty() }
        var status = 200
        val body = if (request.asks) {
            asked++
            said = Json.parseToJsonElement(sent!!).jsonObject
            if (said["done"]?.jsonPrimitive?.contentOrNull == order?.first) order = null
            order?.let { (id, what) -> """{"order":{"id":"$id",${what.drop(1)}}""" } ?: """{"order":null}"""
        } else {
            if ("artwork" !in path) calls += listOfNotNull(request.method.takeIf { it != "GET" }, path, request.url.query?.takeIf { "file_id" in it }, sent?.takeIf { "televisions" in path }).joinToString(" ")
            if (path == "items/f9" || silent && "orders" in path) status = 404
            if ("artwork" in path) null else answer(request.method, path, sent)
        }
        Response.Builder().request(request).protocol(Protocol.HTTP_1_1).code(status).message("").body(body?.toResponseBody() ?: picture.toResponseBody()).build()
    }.build()

    private fun start() {
        androidx.test.platform.app.InstrumentationRegistry.getInstrumentation().setInTouchMode(!isTv)
        val store = app.getSharedPreferences("tvset", 0)
        store.edit().putString("https://home.example.com", """{"identity":{"server_id":"test"},"addresses":{},"token":"t","admin":false}""").commit()
        ui.setContent {
            val input = androidx.compose.ui.platform.LocalInputModeManager.current
            LaunchedEffect(Unit) { if (isTv) input.requestInputMode(androidx.compose.ui.input.InputMode.Keyboard) }
            ParlourPhone(Accounts(store, client), listening)
        }
        click("home.example.com")
        click("Alex")
        shown("Movies")
    }
    @After fun quiet() { ui.runOnIdle { listening.close() } }

    private fun until(what: String, check: () -> Boolean) = try { ui.waitUntil(10_000) { ui.waitForIdle(); check() } }
        catch (e: ComposeTimeoutException) { throw AssertionError("$what: $calls, said $said", e) }
    private fun shown(text: String) = until("no “$text”") { ui.onAllNodesWithText(text).fetchSemanticsNodes().isNotEmpty() }
    private fun gone(text: String) = until("still “$text”") { ui.onAllNodesWithText(text).fetchSemanticsNodes().isEmpty() }
    private fun click(text: String) { shown(text); ui.onAllNodesWithText(text).onFirst().performSemanticsAction(SemanticsActions.OnClick) }
    private fun press(label: String) = ui.onNodeWithContentDescription(label).performSemanticsAction(SemanticsActions.OnClick)
    private fun called(call: String) = until("no “$call”") { call in calls }
    private fun back() = ui.runOnIdle { ui.activity.onBackPressedDispatcher.onBackPressed() }
    private fun picture(name: String) {
        repeat(5) { ui.waitForIdle(); Thread.sleep(50); ui.mainClock.advanceTimeByFrame() }
        val image = ui.runOnIdle { ui.activity.window.decorView.drawToBitmap() }
        File("build/$name-${BuildConfig.FLAVOR}.png").outputStream().use { image.compress(Bitmap.CompressFormat.PNG, 100, it) }
    }

    /** What a phone asks of this TV, until the TV says it did it. */
    private fun order(what: String) { order = "o${++given}" to what; until("not done: $what") { order == null } }
    private fun playing(key: String) = said["playing"]?.takeIf { it is JsonObject }?.jsonObject?.get(key)?.jsonPrimitive?.contentOrNull
    private fun says(title: String?, line: String? = null) = until("it doesn't play $title, $line") { playing("title") == title && playing("line") == line }

    @Test @Config(qualifiers = "w960dp-h540dp-land-mdpi") fun aTvPlaysWhatAPhoneAsksForInPlaceOfWhatItPlayed() {
        assumeTrue(isTv)
        Settings.Global.putString(app.contentResolver, Settings.Global.DEVICE_NAME, "Living room")
        start()
        until("it doesn't say it is on") { asked > 0 }
        assertEquals("Living room" to null, said["name"]!!.jsonPrimitive.content to playing("title"))
        order("""{"action":"watch","item_id":"f1","file_id":"cut"}""")
        called("POST items/f1/playback-info client=android&file_id=cut")
        says("Film 1", "1901")
        gone("Movies")
        // Another title, from a playlist, while that one is open.
        order("""{"action":"watch","item_id":"e2","playlist_id":"pl"}""")
        called("playlists/pl")
        called("POST items/e2/playback-info")
        says("Harbour", "S1:E2 · Low Tide")
        order("""{"action":"tune","channel_id":"c"}""")
        called("livetv/channels/c/playback-info")
        says("101 Harbour News", "Morning Tides")
        order("""{"action":"watch","item_id":"f2"}""")
        says("Film 2", "1902")
        order("""{"action":"stop"}""")
        says(null)
        shown("Movies")
        order("""{"action":"tune","channel_id":"c"}""")
        says("101 Harbour News", "Morning Tides")
        order("""{"action":"stop"}""")
        shown("Movies")
        assertEquals("each is done once", 5, calls.count { it.endsWith("/playback-info") || "/playback-info " in it })
    }

    @Test @Config(qualifiers = "w960dp-h540dp-land-mdpi") fun aTvGoesOnAfterAnOrderItCannotDo() {
        assumeTrue(isTv)
        start()
        until("it doesn't say it is on") { asked > 0 }
        order = "gone" to """{"action":"watch","item_id":"f9"}"""
        until("it doesn't try again") { calls.count { it == "items/f9" } == 2 }
        // Nobody waits for that one any more.
        order = null
        shown("Movies")
        order("""{"action":"watch","item_id":"f1"}""")
        says("Film 1", "1901")
        assertNotEquals("gone", said["done"]?.jsonPrimitive?.contentOrNull)
    }

    @Test @Config(qualifiers = "w960dp-h2000dp-mdpi") fun aTvAlsoObeysForWhatPlaysWithoutAPicture() {
        assumeTrue(isTv)
        start()
        order("""{"action":"pause"}""") // Nothing plays: nothing happens.
        click("Tidewater")
        click("Play")
        says("Tidewater")
        until("not playing") { playing("paused") == "false" && playing("loading") == "false" }
        order("""{"action":"pause"}""")
        until("not paused") { playing("paused") == "true" && ui.runOnIdle { !decoder.playWhenReady } }
        order("""{"action":"seek","position_ms":42000}""")
        until("not moved") { playing("position_ms") == "42000" && ui.runOnIdle { decoder.currentPosition == 42_000L } }
        order("""{"action":"resume"}""")
        until("not going on") { ui.runOnIdle { decoder.playWhenReady } }
        // A film takes its place, and the TV shows what it is of the two that plays.
        order("""{"action":"watch","item_id":"f1"}""")
        says("Film 1", "1901")
        assertFalse(ui.runOnIdle { decoder.playWhenReady })
        order("""{"action":"stop"}""")
        says("Tidewater")
        order("""{"action":"stop"}""")
        says(null)
        assertNull(listening.player)
    }

    @Test @Config(qualifiers = "w960dp-h540dp-land-mdpi") fun aTvIsOnlyOnWhileSomebodySeesIt() {
        assumeTrue(isTv)
        start()
        fun isOn(): Boolean { val before = asked; ui.mainClock.advanceTimeBy(5_000); return asked > before }
        assertTrue(isOn())
        ui.activityRule.scenario.moveToState(Lifecycle.State.CREATED)
        assertFalse(isOn())
        ui.activityRule.scenario.moveToState(Lifecycle.State.RESUMED)
        assertTrue(isOn())
        // Until somebody says who is watching, it is nobody's.
        click("Profiles")
        shown("Alex")
        assertFalse(isOn())
        click("Alex")
        shown("Movies")
        assertTrue(isOn())
    }

    /** A TV's requests stay open until there is something to do. */
    @Test fun aTvSaysWhatChangesAndDoesWhatItIsAsked() = runTest {
        val film = TvPlaying("Film 1", 0, paused = false, loading = false, next = false, durationMs = 6_120_000)
        var began = 0L
        var playing: TvPlaying? = null
        var order: TvOrder? = null
        val heard = mutableListOf<Pair<Long, JsonObject>>()
        val done = mutableListOf<String?>()
        val phone = Phone { _, path, body, _ ->
            if (path == "profiles") return@Phone "[]"
            heard += testScheduler.currentTime to Json.parseToJsonElement(body!!).jsonObject
            withTimeoutOrNull(15_000) { while (order == null) delay(10) }
            """{"order":${order?.let(Json::encodeToString)}}""".also { order = null }
        }
        launch { phone.restore("""{"token":"fixture"}""") }
        runCurrent()
        val tv = backgroundScope.launch { TvSet { testScheduler.currentTime }.obey(phone, "Den", { playing?.run { copy(positionMs = positionMs + if (paused) 0 else testScheduler.currentTime - began) } }) {
            if (it.action == "next") error("nothing follows")
            done += it.action
        } }
        fun after(ms: Long) { advanceTimeBy(ms); runCurrent() }
        fun said() = heard.last().second["playing"]?.jsonObject
        after(40_000)
        assertEquals("once until it is answered", 3, heard.size)
        playing = film; began = testScheduler.currentTime
        after(600)
        assertEquals(listOf(4, "Film 1"), listOf(heard.size, said()!!["title"]!!.jsonPrimitive.content))
        // It says nothing for as long as it just plays on.
        after(14_000)
        assertEquals(4, heard.size)
        playing = film.copy(positionMs = 14_600, paused = true)
        after(600)
        assertEquals(listOf(5, "true"), listOf(heard.size, said()!!["paused"]!!.jsonPrimitive.content))
        playing = film.copy(positionMs = 90_000, paused = true)
        after(600)
        assertEquals(listOf(6, "90000"), listOf(heard.size, said()!!["position_ms"]!!.jsonPrimitive.content))
        // An order is done at once, and named when it asks again.
        order = TvOrder("pause", id = "o1")
        after(200)
        assertEquals(listOf("pause") to "o1", done to heard.last().second["done"]!!.jsonPrimitive.content)
        // One that fails isn't, and the TV goes on.
        order = TvOrder("next", id = "o2")
        after(3_100)
        assertEquals("o1", heard.last().second["done"]!!.jsonPrimitive.content)
        order = TvOrder("stop", id = "o3")
        after(200)
        assertEquals(listOf("pause", "stop") to "o3", done to heard.last().second["done"]!!.jsonPrimitive.content)
        tv.cancel()
    }

    @Test fun whatAPhonePlaysGoesToTheTvItIsTheRemoteOf() {
        assumeFalse(isTv)
        start()
        ui.mainClock.advanceTimeBy(5_000)
        assertFalse("asked for nothing", "televisions" in calls)
        press("Play on a TV")
        shown("No TV is on. Open Parlour on your TV and choose Alex there. It shows up here by itself.")
        picture("remote-none")
        tvs = "[${tv(null)}]"
        shown("Living room")
        shown("Ready")
        picture("remote-list")
        click("Living room")
        shown("What you play starts there")
        shown("Movies")
        picture("remote-ready")
        click("Film 1")
        click("Standard · 1 h 42 min")
        click("Final Cut · 2 h 5 min")
        watched = 600_000
        click("Play on TV")
        shown("On Living room")
        called("""POST televisions/t/orders {"action":"watch","item_id":"f1","file_id":"cut"}""")
        // How far it was watched there shows here.
        shown("Resume on TV")
        picture("remote-title")
        click("On Living room")
        shown("Disconnect")
        picture("remote-page")
        click("Pause")
        shown("Paused")
        press("Forward 30 seconds")
        until("not moved") { calls.last { "orders" in it }.let { "\"seek\"" in it && it.substringAfter("position_ms\":").trimEnd('}').toLong() in 630_000..634_000 } }
        click("Next")
        shown("S1:E2 · Low Tide")
        click("Stop")
        shown("Nothing is playing. Press Play on a film, an episode or a channel, and it starts there.")
        back(); back()
        click("101 Harbour News")
        called("""POST televisions/t/orders {"action":"tune","channel_id":"c"}""")
        click("On Living room")
        shown("Morning Tides")
        ui.onNodeWithContentDescription("Forward 30 seconds").assertDoesNotExist()
        picture("remote-channel")
        assertTrue("$calls", calls.none { it.endsWith("/playback-info") })
        // The phone plays by itself again.
        click("Disconnect")
        shown("Living room")
        back()
        gone("On Living room")
        click("Film 1")
        click("Resume")
        called("POST items/f1/playback-info client=android&file_id=std")
    }

    @Test fun aTvThatDoesntAnswerOrGoesOffIsSaid() {
        assumeFalse(isTv)
        tvs = "[${tv(showing("Film 2", null, 60_000))}]"
        start()
        press("Play on a TV")
        shown("Playing Film 2")
        click("Living room")
        // Something plays there already, so its buttons come first.
        shown("Pause")
        silent = true
        click("Pause")
        shown("Living room isn’t answering. Check that Parlour is open on it.")
        picture("remote-silent")
        back()
        tvs = "[]"
        shown("Living room is no longer on.")
        picture("remote-off")
        press("Close")
        gone("Living room is no longer on.")
        click("Film 1")
        shown("Play")
        ui.onNodeWithText("Play on TV").assertDoesNotExist()
    }
}
