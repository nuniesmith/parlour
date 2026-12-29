package org.parlour.phone

import Owner
import posterPath
import android.app.DownloadManager
import android.graphics.Bitmap
import android.net.Uri
import androidx.activity.ComponentActivity
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.*
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.core.view.drawToBitmap
import kotlinx.coroutines.launch
import kotlinx.serialization.json.*
import okhttp3.*
import okhttp3.ResponseBody.Companion.toResponseBody
import org.junit.After
import org.junit.Assert.*
import org.junit.Assume.assumeFalse
import org.junit.Assume.assumeTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import java.io.File
import java.io.IOException
import java.security.MessageDigest
import java.util.concurrent.CopyOnWriteArrayList

/** Downloads on the real screens, with a stand-in for Android's download manager. */
@androidx.annotation.OptIn(androidx.media3.common.util.UnstableApi::class)
@OptIn(ExperimentalTestApi::class, kotlinx.coroutines.ExperimentalCoroutinesApi::class)
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34], qualifiers = "w390dp-h820dp-xhdpi")
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class DownloadsTest {
    @get:Rule val ui = createAndroidComposeRule<ComponentActivity>(kotlinx.coroutines.test.StandardTestDispatcher())

    private val app = RuntimeEnvironment.getApplication()
    private val manager = shadowOf(app.getSystemService(DownloadManager::class.java))
    private val files by lazy { Downloads(app, pause = 20) }
    private var decoder = Screenless()
    private val listening by lazy { Listening(app, files) { Screenless().also { decoder = it } } }
    private val store = app.getSharedPreferences("downloads-test", 0)
    private val sent = CopyOnWriteArrayList<String>()
    private var reachable = true
    private var pin = false
    private val film = "moving pictures".toByteArray()
    private var filmReady = true
    private val sounds = listOf("first", "second").map { it.toByteArray() }
    private fun hash(bytes: ByteArray) = MessageDigest.getInstance("SHA-256").digest(bytes).joinToString("") { "%02x".format(it) }

    private fun answer(request: Request): String {
        val path = request.url.encodedPath.substringAfter("/api/v1/")
        if (request.method != "GET") sent += "${request.method} $path " + request.body?.let { okio.Buffer().also(it::writeTo).readUtf8() }
        return when {
            path == "server/identity" -> """{"server_id":"srv"}"""
            path == "profiles" -> """[{"id":"p","name":"Alex","has_pin":$pin},{"id":"q","name":"Sam","has_pin":false}]"""
            path == "auth/me" -> """{"active_profile":{"id":"p","name":"Alex","has_pin":$pin}}"""
            path == "feedback" -> "{}"
            path.startsWith("recommendations") || path.startsWith("requests") || path.endsWith("/bookmarks") || path.startsWith("playlists") -> "[]"
            path == "home" -> """{"libraries":[{"name":"Books","id":"b","kind":"audiobooks"},{"name":"Music","id":"m","kind":"music"}],"recently_added":[{"id":"f","title":"Harbour","kind":"movie"},{"id":"s","title":"Lantern Bay","kind":"series"}]}"""
            path == "items/s" -> """{"id":"s","title":"Lantern Bay","kind":"series"}"""
            path == "items/s/next-episodes" -> """[{"id":"f","title":"Harbour","kind":"episode","season_number":1,"episode_number":4},{"id":"g","title":"Night","kind":"episode","season_number":1,"episode_number":5}]"""
            path == "items/g/download" -> """{"downloadable":false,"reason":"needs_conversion","files":[]}"""
            path == "music/albums" -> "[${album()}]"
            path == "music/genres" -> "[]"
            path == "music/albums/al" -> album(""","tracks":[${listOf("w" to "Low Water", "k" to "Kelp").joinToString(",") { (id, title) ->
                """{"id":"$id","library_id":"m","album_id":"al","album":"Tidewater Songs","title":"$title","artists":[],"has_cover":true,"is_favorite":false,"file_id":"f$id","duration_ms":60000,"stream_url":"/api/v1/stream/$id","plan":{"action":"DirectPlay"}}""" }}]""")
            path == "music/albums/al/download" -> """{"downloadable":true,"version":"a1-0123456789abcdef","files":[${sounds.withIndex().joinToString(",") { (i, bytes) ->
                """{"file_id":"f$i","item_id":"${listOf("w", "k")[i]}","name":"$i.flac","start_ms":0,"size_bytes":${bytes.size},"sha256":"${hash(bytes)}","url":"/api/v1/stream/$i?token=x"}""" }}]}"""
            path == "audiobooks/home" -> """{"continue_listening":[$book],"recently_added":[]}"""
            path == "audiobooks/t" -> book
            path == "audiobooks/t/download" -> """{"downloadable":true,"version":"v1-0123456789abcdef","files":[${sounds.withIndex().joinToString(",") { (i, bytes) ->
                """{"name":"$i.mp3","start_ms":${i * 60_000},"size_bytes":${bytes.size},"sha256":"${hash(bytes)}","url":"/api/v1/stream/$i?token=x"}""" }}]}"""
            path == "items/f" -> """{"id":"f","title":"Harbour","kind":"movie","overview":"The boats stay in.","user_state":{"position_ms":20000,"played":false,"is_favorite":false}}"""
            path == "items/f/download" -> if (!filmReady) """{"downloadable":false,"reason":"needs_conversion","files":[]}""" else """{"downloadable":true,"version":"f1-0123456789abcdef",
                "files":[{"file_id":"ff","name":"Harbour.mkv","start_ms":0,"duration_ms":100000,"size_bytes":${film.size},"sha256":"${hash(film)}","url":"/api/v1/stream/ff?token=x"}],
                "video":{"audio_stream_index":2,"audio_streams":[{"stream_index":1,"language":"de"},{"stream_index":2,"language":"en"}],"subtitles":[{"id":"c","language":"en","url":"/api/v1/subtitles/c?token=x"}]}}"""
            path == "subtitles/c" -> "WEBVTT"
            path == "sync/progress" -> """{"results":[{"status":"applied"}]}"""
            path.endsWith("/progress") && request.method == "PUT" -> """{"position_ms":${Regex("position_ms\":(\\d+)").find(sent.last())!!.groupValues[1]},"finished":false}"""
            path.startsWith("playback/") -> """{"session_id":"s"}"""
            else -> "{}"
        }
    }
    private val book = """{"id":"t","library_id":"b","title":"Tidewater","authors":["Mara Finch"],"has_cover":true,"duration_ms":120000,"progress":{"position_ms":70000,"finished":false},
        "tracks":[{"start_ms":0,"stream_url":"/api/v1/t/one"},{"start_ms":60000,"stream_url":"/api/v1/t/two"}],"chapters":[{"title":"Ebb","start_ms":0,"end_ms":120000}]}"""

    private fun album(more: String = "") = """{"id":"al","library_id":"m","title":"Tidewater Songs","artists":[{"id":"a","name":"Mara Finch"}],"has_cover":true,"track_count":2,"duration_ms":120000,"is_favorite":false$more}"""

    @Before fun saved() {
        store.edit().clear().putString("https://home.example.com", """{"identity":{"server_id":"srv"},"addresses":{},"token":"t","admin":false}""").commit()
    }

    /** What the server answers with. */
    private var status = 200
    private val client by lazy {
        val picture = java.io.ByteArrayOutputStream().also { Bitmap.createBitmap(300, 300, Bitmap.Config.ARGB_8888).apply { eraseColor(0xff2e5a7a.toInt()) }.compress(Bitmap.CompressFormat.PNG, 100, it) }.toByteArray()
        OkHttpClient.Builder().addInterceptor(noPhone).addInterceptor { chain ->
            if (!reachable) throw IOException()
            val asked = chain.request()
            Response.Builder().request(asked).protocol(Protocol.HTTP_1_1).code(status).message("")
                .body(if ("artwork" in asked.url.encodedPath) picture.toResponseBody() else answer(asked).toResponseBody()).build()
        }.build()
    }
    private fun show() = ui.setContent { ParlourPhone(Accounts(store, client), listening) }
    private fun signIn() {
        click("home.example.com"); click("Alex")
        if (pin) { ui.onNode(hasSetTextAction()).performTextInput("4321"); click("Continue") }
        shown("Search")
    }

    @After fun quiet() { ui.runOnIdle { listening.close(); listening.keep?.close() } }

    private fun until(what: String, check: () -> Boolean) = try { ui.waitUntil(10_000) { ui.waitForIdle(); shadowOf(android.os.Looper.getMainLooper()).idleFor(java.time.Duration.ofMillis(100)); check() } }
        catch (e: ComposeTimeoutException) { throw AssertionError("$what: $sent", e) }
    private fun shown(text: String) = until("no “$text”") { ui.onAllNodesWithText(text).fetchSemanticsNodes().isNotEmpty() }
    private fun click(text: String) { shown(text); ui.onAllNodesWithText(text).onFirst().performSemanticsAction(SemanticsActions.OnClick) }
    /** The player looks at its place every half second. */
    private fun moved(to: Long, place: Long) {
        ui.runOnIdle { decoder.move(to) }
        until("not moved") { ui.runOnIdle { listening.player!!.position >= place } }
    }
    private fun back() = ui.runOnIdle { ui.activity.onBackPressedDispatcher.onBackPressed() }
    private fun picture(name: String) {
        repeat(5) { ui.waitForIdle(); Thread.sleep(50); ui.mainClock.advanceTimeByFrame() }
        val image = ui.runOnIdle { ui.activity.window.decorView.drawToBitmap() }
        File("build/$name.png").outputStream().use { image.compress(Bitmap.CompressFormat.PNG, 100, it) }
    }

    /** The download manager finishes with [bytes], or fails without. */
    private fun arrive(url: String, bytes: ByteArray?) {
        val request = (0 until 20L).mapNotNull { manager.getRequest(it) }.last { url in shadowOf(it).uri.toString() }
        if (bytes != null) File(shadowOf(request).destination.path!!).apply { parentFile!!.mkdirs() }.writeBytes(bytes)
        shadowOf(request).status = if (bytes == null) DownloadManager.STATUS_FAILED else DownloadManager.STATUS_SUCCESSFUL
    }
    private fun download() {
        click("Tidewater"); click("Download to this device")
        until("not asked for") { manager.requestCount == 2 }
        arrive("stream/0", sounds[0]); arrive("stream/1", sounds[1])
        shown("On this device · 1 kB")
    }

    @Test fun aBookIsDownloadedAndHeardWithoutTheServer() {
        assumeFalse(isTv)
        show(); signIn()
        click("Tidewater"); click("Download to this device")
        until("not asked for") { manager.requestCount == 2 }
        shown("Cancel")
        picture("downloads-progress")
        arrive("stream/0", sounds[0]); arrive("stream/1", sounds[1])
        shown("On this device · 1 kB")
        assertEquals("the transfers are tidied away", 0, manager.requestCount)
        back(); shown("Downloads"); back()

        reachable = false
        click("Alex’s downloads")
        shown("Tidewater")
        picture("downloads-offline")
        click("Tidewater")
        click("Resume at 1:10")
        until("not from the device") { ui.runOnIdle { decoder.opened.lastOrNull()?.localConfiguration?.uri == Uri.fromFile(files.root.walk().first { hash(sounds[1]) in it.name }) } }
        assertEquals(10_000, ui.runOnIdle { decoder.currentPosition })
        moved(30_000, 90_000)
        click("Pause")
        shown("Parlour can't be reached. Your place is kept on this device and sent later.")
        picture("downloads-playing")
        assertTrue("$sent", sent.none { it.startsWith("POST playback") })

        reachable = true
        back(); back(); signIn()
        until("not sent") { sent.any { it.startsWith("POST sync/progress") && "\"position_ms\":90000" in it } }
        ui.runOnIdle { assertNull("the offline player is gone", listening.player) }
    }

    @Test fun anAlbumIsDownloadedAndHeardWithoutTheServer() {
        assumeFalse(isTv)
        show(); signIn()
        click("Music"); click("Tidewater Songs"); click("Download to this device")
        until("not asked for") { manager.requestCount == 2 }
        arrive("stream/0", sounds[0]); arrive("stream/1", sounds[1])
        shown("On this device · 1 kB")
        picture("album-kept")
        back(); back(); shown("Downloads"); back()

        reachable = false
        click("Alex’s downloads")
        shown("Mara Finch")
        click("Tidewater Songs")
        shown("Kelp")
        picture("album-offline")
        fun file(bytes: ByteArray) = until("not from the device") { ui.runOnIdle { decoder.opened.lastOrNull()?.localConfiguration?.uri == Uri.fromFile(files.root.walk().first { hash(bytes) in it.name }) } }
        click("Play")
        file(sounds[0])
        ui.runOnIdle { decoder.move(60_000, ended = true) }
        file(sounds[1])
        // Its files go, so it can't play on.
        click("Remove")
        until("still playing") { ui.runOnIdle { listening.music == null } }
        assertTrue(files.root.walk().none { it.extension == "flac" })
    }

    /** The film's own player, without its screen. */
    private fun watched(player: Screenless, work: suspend (Viewing) -> Unit) {
        val scope = kotlinx.coroutines.CoroutineScope(kotlinx.coroutines.Dispatchers.Main)
        lateinit var viewing: Viewing
        val job = ui.runOnIdle {
            viewing = Viewing(Accounts(store), "https://home.example.com", parlour.api.Video(id = "f", title = "Harbour", kind = "movie"), player, { android.os.SystemClock.elapsedRealtime() },
                Connection("https://home.example.com", offline = true).apply { keep = listening.keep }, files::file) { error("not asked of the server") }
            scope.launch { viewing.run() }
        }
        until("not opened") { ui.runOnIdle { player.opened.isNotEmpty() } }
        kotlinx.coroutines.runBlocking { work(viewing) }
        ui.runOnIdle { job.cancel() }
        until("not closed") { job.isCompleted }
    }

    @Test fun aFilmIsDownloadedAndWatchedWithoutTheServer() {
        assumeFalse(isTv)
        show(); signIn()
        click("Harbour"); click("Download to this device")
        until("not asked for") { manager.requestCount == 1 }
        assertTrue("the device says what it plays", sent.any { it.startsWith("POST items/f/download") && "\"caps\"" in it })
        val request = (0 until 20L).mapNotNull { manager.getRequest(it) }.last()
        assertFalse("waits for Wi-Fi", android.app.DownloadManager.Request::class.java.getDeclaredField("mMeteredAllowed").apply { isAccessible = true }.getBoolean(request))
        arrive("stream/ff", film)
        shown("On this device · 1 kB")
        picture("film-kept")
        back(); back()

        reachable = false
        click("Alex’s downloads"); click("Harbour")
        shown("The boats stay in.")
        assertTrue("nothing the server would have to hear", ui.onAllNodesWithText("Watched").fetchSemanticsNodes().isEmpty())
        picture("film-offline")
        val player = ui.runOnIdle { Screenless() }
        fun sound(id: String) = androidx.media3.common.Tracks.Group(androidx.media3.common.TrackGroup(id, androidx.media3.common.Format.Builder().setSampleMimeType("audio/mp4a-latm").build()), false,
            intArrayOf(androidx.media3.common.C.FORMAT_HANDLED), booleanArrayOf(id == "de"))
        player.tracks = androidx.media3.common.Tracks(listOf(sound("de"), sound("en")))
        watched(player) { viewing ->
            val opened = player.opened.single().localConfiguration!!
            assertEquals(film.toList(), File(opened.uri.path!!).readBytes().toList())
            assertEquals("WEBVTT", File(opened.subtitleConfigurations.single().uri.path!!).readText())
            assertEquals("its place when it was kept", 20_000, ui.runOnIdle { player.currentPosition })
            until("the wrong sound") { ui.runOnIdle { player.currentTracks.groups.single { it.isSelected }.mediaTrackGroup.id == "en" } }
            ui.runOnIdle { viewing.listen(1) }
            until("not switched") { ui.runOnIdle { viewing.heard == 1 && player.currentTracks.groups.single { it.isSelected }.mediaTrackGroup.id == "de" } }
            ui.runOnIdle { player.move(50_000) }
            until("not followed") { ui.runOnIdle { viewing.plan != null && player.currentPosition == 50_000L } }
        }
        assertTrue("$sent", sent.none { it.startsWith("POST playback") })

        reachable = true
        back(); back(); signIn()
        until("not sent") { sent.any { it.startsWith("POST sync/progress") && "\"item_id\":\"f\",\"position_ms\":50000" in it } }
    }

    @Test fun aFilmThatNeedsConvertingSaysSo() {
        assumeFalse(isTv)
        filmReady = false
        show(); signIn()
        click("Harbour"); click("Download to this device")
        shown("This server can't convert this video for a phone.")
        assertEquals(0, manager.requestCount)
    }

    @Test fun aShowsNextEpisodesAreKept() {
        assumeFalse(isTv)
        show(); signIn()
        click("Lantern Bay"); click("Download next 3 episodes")
        shown("S1:E4 · Harbour"); shown("S1:E5 · Night")
        shown("This server can't convert this video for a phone.")
        until("not asked for") { manager.requestCount == 1 }
        arrive("stream/ff", film)
        shown("On this device · 1 kB")
        picture("next-episodes")
        assertEquals(listOf("f"), ui.runOnIdle { listening.keep!!.kept.map { it.id } })
    }

    @Test fun aLargeFileStaysWhereAndroidSavedIt() {
        val sha = hash(film)
        val path = "srv-p/f/$sha.mkv"
        val large = Downloads(app, pause = 20, large = 4)
        large.write("srv-p/kept.json", "{}")
        fun fetch(bytes: ByteArray) {
            large.fetch(path, "https://home.example.com/stream/ff", sha, true)
            arrive("stream/ff", bytes)
            val until = System.currentTimeMillis() + 5000
            while (large.arrived(path) >= 0) { check(System.currentTimeMillis() < until); Thread.sleep(10) }
        }
        fetch("a proxy's error page".toByteArray())
        assertFalse(large.has(path))
        fetch(film)
        assertTrue(large.has(path))
        assertFalse("no second copy", File(large.root, path).exists())
        assertEquals(film.toList(), large.file(path).readBytes().toList())
        val kept = large.file(path)
        large.write("srv-p", null)
        assertFalse(kept.exists()); assertFalse(large.has(path))
    }

    @Test fun losingTheServerWhilePlayingKeepsThePlaceAndSendsItLater() {
        assumeFalse(isTv)
        show(); signIn(); download()
        click("Resume at 1:10")
        until("not online") { sent.any { it.startsWith("POST playback/start") } }
        reachable = false
        moved(20_000, 80_000)
        click("Pause")
        shown("Parlour can't be reached. Your place is kept on this device and sent later.")
        reachable = true
        ui.mainClock.advanceTimeBy(31_000)
        until("not sent") { sent.any { it.startsWith("POST sync/progress") && "\"position_ms\":80000" in it } }
    }

    @Test fun aDownloadPlaysWhileTheServerAnswersWithErrors() {
        assumeFalse(isTv)
        show(); signIn(); download(); back()
        status = 500
        click("Downloads"); click("Tidewater"); click("Resume at 1:10")
        moved(20_000, 80_000)
        click("Pause")
        shown("Parlour can't be reached. Your place is kept on this device and sent later.")
        val own = Connection("https://home.example.com", "t", client).apply { keep = listening.keep }
        assertTrue(kotlinx.coroutines.runBlocking { own.cover(posterPath("t", large = true)) }.isNotEmpty())
        status = 200
        ui.mainClock.advanceTimeBy(31_000)
        until("not sent") { sent.any { it.startsWith("POST sync/progress") && "\"position_ms\":80000" in it } }
    }

    @Test fun aPinIsAskedForWithoutTheServerAndForgetRemovesEverything() {
        assumeFalse(isTv)
        pin = true
        show(); signIn(); download()
        back(); back()
        reachable = false
        click("Alex’s downloads")
        ui.onAllNodes(hasSetTextAction()).onFirst().performTextInput("1111"); click("Open")
        shown("That PIN is not right.")
        ui.onAllNodes(hasSetTextAction()).onFirst().performTextReplacement("4321"); click("Open")
        shown("On this device · 1 kB")
        back()
        click("Forget")
        until("still there") { files.folders().isEmpty() }
        until("still offered") { ui.onAllNodesWithText("Alex’s downloads").fetchSemanticsNodes().isEmpty() }
    }

    @Test fun aTvHasNoDownloads() {
        assumeTrue(isTv)
        ui.setContent { }
        ui.runOnIdle { assertNull(Listening(app).also { it.hold(Connection("https://home.example.com", "t"), Owner("srv", "p", "Alex", false, "https://home.example.com")) }.keep) }
    }

    @Test fun onlyAFileWithTheRightHashCounts() {
        val sha = hash(sounds[0])
        files.write("srv-p/kept.json", "{}"); files.write("srv-p/t/0", "page")
        fun ask() = files.fetch("srv-p/t/$sha.mp3", "https://home.example.com/stream/0", sha, false)
        fun ended() { val until = System.currentTimeMillis() + 5000; while (files.arrived("srv-p/t/$sha.mp3") >= 0) { check(System.currentTimeMillis() < until); Thread.sleep(10) } }
        ask(); ask()
        assertEquals("asked for once", 1, manager.requestCount)
        arrive("stream/0", "a proxy's error page".toByteArray()); ended()
        assertFalse(files.has("srv-p/t/$sha.mp3"))
        ask(); arrive("stream/0", null); ended()
        assertFalse(files.has("srv-p/t/$sha.mp3"))
        // The app starts again while Android is still fetching.
        ask()
        val next = Downloads(app, pause = 20)
        assertEquals(0L, next.arrived("srv-p/t/$sha.mp3"))
        arrive("stream/0", sounds[0])
        while (next.arrived("srv-p/t/$sha.mp3") >= 0) Thread.sleep(10)
        assertTrue(next.has("srv-p/t/$sha.mp3"))
        // The first one is still at it here, and copies the file too.
        until("something is left") { File(next.root, "srv-p/t").list()!!.toSet() == setOf("0", "$sha.mp3") }
        // Removed before it arrived: it doesn't come back.
        next.fetch("srv-p/u/$sha.mp3", "https://home.example.com/stream/0", sha, false)
        next.cancel("srv-p/u")
        assertEquals(-1L, next.arrived("srv-p/u/$sha.mp3"))
        assertEquals(0, manager.requestCount)
    }
}
