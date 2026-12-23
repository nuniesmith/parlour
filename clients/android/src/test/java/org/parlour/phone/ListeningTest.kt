package org.parlour.phone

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
    /** How long the server takes to save a place. */
    private var slow = 0L

    private val picture = ByteArrayOutputStream().also { out ->
        Bitmap.createBitmap(300, 300, Bitmap.Config.ARGB_8888).also { Canvas(it).drawColor(0xff2e5a7a.toInt()) }.compress(Bitmap.CompressFormat.PNG, 100, out)
    }.toByteArray()

    // Two files of 60 s; chapters at 0, 40 and 80 s.
    private fun book(id: String, title: String, at: Long) = """{"id":"$id","library_id":"b","title":"$title","authors":["Mara Finch"],"narrators":["Ivo Kerr"],"has_cover":true,
        "duration_ms":120000,"overview":"A keeper’s log.","progress":{"position_ms":$at,"finished":false},
        "tracks":[{"index":0,"start_ms":0,"duration_ms":60000,"stream_url":"/api/v1/$id/one"},{"index":1,"start_ms":60000,"duration_ms":60000,"stream_url":"/api/v1/$id/two"}],
        "chapters":[{"title":"Ebb","start_ms":0,"end_ms":40000},{"title":"Slack","start_ms":40000,"end_ms":80000},{"title":"Flood","start_ms":80000,"end_ms":120000}]}"""
    private val tidewater = book("t", "Tidewater", 70_000)
    private val harbour = book("h", "Harbour Lights", 0)

    private fun episode(id: String, title: String, more: String) = """{"id":"$id","podcast_id":"c","show_title":"Calm Show","library_id":"o","title":"$title","downloaded":false,
        "artwork_url":"/api/v1/podcasts/c/artwork","stream_url":"/api/v1/podcast-episodes/$id/stream?token=x","published_at":"2026-12-20T00:00:00Z",$more}"""
    private val cut = episode("e1", "The longer cut", """"delivery":"enclosure","length_ms":60000,"progress":{"position_ms":20000,"finished":false},
        "description":"<p>From the publisher.</p><p>See <a href=\"https://calm.example.test/\">our site</a>.</p><script>alert(1)</script>"""")
    private val unknown = episode("e2", "No length given", """"delivery":"enclosure","progress":{"position_ms":0,"finished":false}""")
    private val calm = """{"id":"c","title":"Calm Show","author":"Ann Field","artwork_url":"/api/v1/podcasts/c/artwork","episode_count":2,"finished_count":0,"in_progress_count":1,"description":"Long talks."}"""

    private fun answer(request: Request): String {
        val path = request.url.encodedPath.substringAfter("/api/v1/")
        val sent = request.body?.let { okio.Buffer().also(it::writeTo).readUtf8() }?.takeIf { it.isNotEmpty() }?.let { Json.parseToJsonElement(it).jsonObject }
        if (request.method != "GET") {
            if (path == "audiobooks/t/progress") Thread.sleep(slow)
            writes += listOfNotNull(request.method, path, sent?.get("position_ms"), sent?.get("finished"), sent?.get("title"), sent?.get("client_name")).joinToString(" ")
        } else reads += path + request.url.encodedQuery?.let { "?$it" }.orEmpty()
        return when {
            path == "server/identity" -> """{"server_id":"test"}"""
            path == "profiles" -> """[{"id":"p","name":"Alex","has_pin":false},{"id":"q","name":"Sam","has_pin":false}]"""
            path == "home" -> """{"libraries":[{"name":"Books","id":"b","kind":"audiobooks"},{"name":"Podcasts","id":"o","kind":"podcasts"}]}"""
            path == "audiobooks/home" -> """{"continue_listening":[$tidewater],"recently_added":[$harbour],"continue_series":[{"book":$harbour,"series_name":"The Coast","series_id":"s"}]}"""
            path == "audiobooks" -> if (request.url.queryParameter("q") == "zzz") "[]" else "[$harbour,$tidewater]"
            path == "podcasts" -> """[$calm,{"id":"d","title":"Finished Tales","episode_count":3,"finished_count":3}]"""
            path == "podcasts/c" -> calm.dropLast(1) + ""","episodes":[$cut,$unknown]}"""
            path == "podcast-episodes/e1" -> cut
            path == "podcast-episodes/e2" -> unknown
            path == "podcast-episodes/e1/chapters" -> """{"chapters":[{"title":"Hello","start_ms":0},{"title":"Letters","start_ms":30000}]}"""
            path == "search" -> """{"items":[],"podcasts":[{"id":"c","title":"Calm Show","author":"Ann Field"}]}"""
            path == "audiobooks/t" -> tidewater
            path == "audiobooks/h" -> harbour
            path.endsWith("/bookmarks") -> if (request.method == "POST") "{}".also { bookmarks = """[{"id":"m","position_ms":${sent!!["position_ms"]},"title":${sent["title"]},"created_at":"2026-12-23T00:00:00Z"}]""" } else bookmarks
            path.endsWith("/progress") && request.method == "PUT" -> """{"position_ms":${sent!!["position_ms"] ?: 0},"finished":${sent["finished"] ?: false}}"""
            path.startsWith("playback/") -> """{"session_id":"s"}"""
            else -> "{}"
        }
    }

    private fun start() {
        androidx.test.platform.app.InstrumentationRegistry.getInstrumentation().setInTouchMode(!isTv)
        val client = OkHttpClient.Builder().addInterceptor { chain ->
            val body = if ("artwork" in chain.request().url.encodedPath) picture.toResponseBody() else answer(chain.request()).toResponseBody()
            Response.Builder().request(chain.request()).protocol(Protocol.HTTP_1_1).code(200).message("").body(body).build()
        }.build()
        val store = RuntimeEnvironment.getApplication().getSharedPreferences("listening", 0)
        store.edit().putString("https://home.example.com", """{"identity":{"server_id":"test"},"addresses":{},"token":"t","admin":false}""").commit()
        ui.setContent {
            val input = androidx.compose.ui.platform.LocalInputModeManager.current
            LaunchedEffect(Unit) { if (isTv) input.requestInputMode(androidx.compose.ui.input.InputMode.Keyboard) }
            ParlourPhone(Accounts(store, client), listening)
        }
        click("home.example.com")
        click("Alex")
        shown("Books")
    }

    @After fun quiet() { ui.runOnIdle { listening.close() } }

    private fun until(what: String, check: () -> Boolean) = try { ui.waitUntil(10_000) { ui.waitForIdle(); check() } }
        catch (e: ComposeTimeoutException) { throw AssertionError("$what: $writes $reads", e) }
    private fun shown(text: String) = until("no “$text”") { ui.onAllNodesWithText(text).fetchSemanticsNodes().isNotEmpty() }
    private fun click(text: String) { shown(text); ui.onAllNodesWithText(text).onFirst().performSemanticsAction(SemanticsActions.OnClick) }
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
        wrote("""POST playback/start 70000 "Parlour Android"""")
        shown("Slack")
        picture("listen-book")
        click("Pause")
        wrote("PUT audiobooks/t/progress 70000")
        ui.runOnIdle { decoder.move(12_000) }
        click("+30 s")
        wrote("PUT audiobooks/t/progress 100000")
        ui.runOnIdle { listening.close() }
        shown("Resume at 1:40")
        click("Resume at 1:40")
        loaded("/api/v1/t/two", 40_000)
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
        wrote("""POST playback/start 70000 "Parlour Android"""")
        back()
        shown("1 min left")
        picture("listen-mini")
        // The same profile keeps its book.
        click("Profiles")
        click("Alex")
        shown("Books")
        ui.runOnIdle { assertNotNull(listening.player); assertTrue(decoder.playWhenReady) }
        slow = 500
        click("Profiles")
        click("Sam")
        wrote("POST profiles/q/select")
        ui.runOnIdle { assertNull(listening.player) }
        val all = writes.toList()
        assertTrue("$all", all.indexOf("PUT audiobooks/t/progress 70000") in 0 until all.indexOf("POST profiles/q/select"))
        assertTrue("$all", all.indexOf("POST playback/stopped 70000") in 0 until all.indexOf("POST profiles/q/select"))
        assertTrue("$all", all.last() == "POST profiles/q/select")
    }

    @Test fun booksAreSearchedMarkedAndFinished() {
        assumeFalse(isTv)
        start()
        click("Books")
        click("All books")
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
        shown("All books")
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

    @Test fun anEpisodePlaysAtItsShowsSpeedAndKeepsItsOwnPlace() {
        assumeFalse(isTv)
        start()
        click("Podcasts")
        shown("2 episodes · 1 in progress")
        shown("Finished Tales")
        picture("podcast-library")
        click("Current")
        until("a finished show stays") { ui.onAllNodesWithText("Finished Tales").fetchSemanticsNodes().isEmpty() }
        click("Calm Show")
        shown("20 Dec 2026 · 1 min left")
        picture("podcast-show")
        ui.onNodeWithContentDescription("Mark No length given as played").performClick()
        wrote("PUT podcast-episodes/e2/progress true")
        click("The longer cut")
        shown("Letters")
        assertTrue("$reads", "podcast-episodes/e1?client=android" in reads)
        assertTrue(ui.onAllNodesWithText("alert(1)", substring = true).fetchSemanticsNodes().isEmpty())
        click("Resume at 0:20")
        loaded("/api/v1/podcast-episodes/e1/stream?token=x", 20_000)
        wrote("""POST playback/start 20000 "Parlour Android"""")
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
        focused("Books")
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
        focused("Books")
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
}
