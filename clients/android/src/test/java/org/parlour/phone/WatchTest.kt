package org.parlour.phone

import PLAIN_CAPS
import android.content.pm.PackageManager
import android.graphics.Bitmap
import android.os.Looper
import android.view.KeyEvent
import android.view.MotionEvent
import android.view.View
import android.view.ViewGroup
import androidx.activity.ComponentActivity
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.test.*
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.core.view.children
import androidx.core.view.drawToBitmap
import androidx.media3.common.*
import androidx.media3.datasource.DataSpec
import androidx.media3.datasource.HttpDataSource
import androidx.media3.exoplayer.source.LoadEventInfo
import androidx.media3.exoplayer.source.MediaLoadData
import androidx.media3.exoplayer.upstream.LoadErrorHandlingPolicy.LoadErrorInfo
import com.google.common.util.concurrent.Futures
import com.google.common.util.concurrent.ListenableFuture
import kotlinx.serialization.json.*
import okhttp3.*
import okhttp3.ResponseBody.Companion.toResponseBody
import org.junit.Assert.*
import org.junit.Assume.assumeFalse
import org.junit.Assume.assumeTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import parlour.api.Video
import java.io.File
import java.io.IOException
import java.util.concurrent.CopyOnWriteArrayList

/** A player that is always ready: the test moves its playhead. */
@androidx.annotation.OptIn(androidx.media3.common.util.UnstableApi::class)
internal class Screenless : SimpleBasePlayer(Looper.getMainLooper()) {
    val opened = mutableListOf<MediaItem>()
    var tracks: Tracks = Tracks.EMPTY
    var ready = true
    private var parameters = TrackSelectionParameters.DEFAULT
    private var on = false
    private var status = STATE_IDLE
    private var error: PlaybackException? = null
    private var at = 0L
    private var pace = PlaybackParameters.DEFAULT
    private var loudness = 1f

    override fun getState(): State = State.Builder()
        .setAvailableCommands(Player.Commands.Builder().addAllCommands().build())
        .setPlaylist(opened.takeLast(1).map { MediaItemData.Builder(opened.size).setMediaItem(it).setTracks(if (status == STATE_IDLE) Tracks.EMPTY else tracks)
            .setIsSeekable(true).setDurationUs(100_000_000).build() })
        .setPlayWhenReady(on, PLAY_WHEN_READY_CHANGE_REASON_USER_REQUEST).setPlaybackState(status).setPlayerError(error)
        .setPlaybackParameters(pace).setVolume(loudness).setTrackSelectionParameters(parameters).setContentPositionMs { at }.build()

    fun move(ms: Long, ended: Boolean = false) { at = ms; status = if (ended) STATE_ENDED else STATE_READY; invalidateState() }
    fun fail(code: Int) { error = PlaybackException("", null, code); status = STATE_IDLE; invalidateState() }

    private fun done(): ListenableFuture<*> = Futures.immediateVoidFuture()
    override fun handleSetMediaItems(items: MutableList<MediaItem>, index: Int, position: Long) = done().also { opened += items; at = position }
    override fun handlePrepare() = done().also { error = null; status = if (ready) STATE_READY else STATE_BUFFERING }
    override fun handleSetPlayWhenReady(play: Boolean) = done().also { on = play }
    override fun handleSeek(index: Int, position: Long, command: Int) = done().also { at = position; if (error == null) status = STATE_READY }
    override fun handleSetPlaybackParameters(value: PlaybackParameters) = done().also { pace = value }
    override fun handleSetVolume(value: Float) = done().also { loudness = value }
    override fun handleSetAudioAttributes(value: AudioAttributes, focus: Boolean) = done()
    override fun handleStop() = done().also { status = STATE_IDLE }
    override fun handleSetTrackSelectionParameters(value: TrackSelectionParameters) = done().also {
        parameters = value
        val wanted = value.overrides.values.map { it.mediaTrackGroup }
        if (wanted.isNotEmpty()) tracks = Tracks(tracks.groups.map { Tracks.Group(it.mediaTrackGroup, false, intArrayOf(C.FORMAT_HANDLED), booleanArrayOf(it.mediaTrackGroup in wanted)) })
    }
    override fun handleSetVideoOutput(output: Any) = done()
    override fun handleClearVideoOutput(output: Any?) = done()
    override fun handleRelease() = done()
}

@OptIn(ExperimentalTestApi::class, kotlinx.coroutines.ExperimentalCoroutinesApi::class, androidx.compose.ui.ExperimentalComposeUiApi::class)
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34], qualifiers = "w820dp-h390dp-land-xhdpi")
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class WatchTest {
    // Unlike the default, this one comes back to the main thread after a request.
    @get:Rule val ui = createAndroidComposeRule<ComponentActivity>(kotlinx.coroutines.test.StandardTestDispatcher())

    private val player by lazy { Screenless() }
    private val calls = CopyOnWriteArrayList<String>()
    private var kind = "hls"
    private var skip = "button"
    private var resume = 6_000
    private var autoplay = true
    /** How many files e1 is in. */
    private var parts = 1
    /** Paths the server refuses, with their status; 0 is no answer. */
    private val refused = mutableMapOf<String, Int>()
    private var closed = false
    private var open by mutableStateOf(true)

    private fun plan(id: String, audio: Int, part: Int) = buildJsonObject {
        val number = id.removePrefix("e").toInt()
        val split = parts > 1 && number == 1
        if (split) {
            putJsonObject("part") { put("index", part); put("count", parts) }
            if (part < parts) putJsonObject("next_part") { put("file_id", "f1-${part + 1}"); put("index", part + 1) }
        }
        put("item_id", id); put("file_id", if (split) "f1-$part" else "f$number"); put("stream_url", "/api/v1/stream/f$number?a=$audio"); put("stream_kind", kind)
        put("resume_position_ms", if (number == 1 && part == 1) resume else 0); put("duration_ms", 100_000)
        putJsonArray("subtitles") { addJsonObject { put("id", "c$number"); put("url", "/api/v1/subtitles/c$number"); put("language", "en") } }
        put("audio_stream_index", audio)
        put("audio_streams", Json.parseToJsonElement("""[{"stream_index":1,"codec":"aac","language":"de"},{"stream_index":2,"codec":"aac","language":"en"},{"stream_index":3,"codec":"dts","language":"en"},{"stream_index":4,"codec":"aac","language":"en"}]"""))
        if (!split) put("segments", Json.parseToJsonElement("""[{"kind":"intro","start_ms":5000,"end_ms":15000},{"kind":"credits","start_ms":80000,"end_ms":100000}]"""))
        put("segment_skip", skip); put("autoplay_next", autoplay)
        put("trickplay", Json.parseToJsonElement("""{"interval_ms":10000,"width":32,"height":18,"columns":3,"rows":2,"count":10,
            "sheets":["/api/v1/trickplay/f/k/sheet-000.jpg?token=a","/api/v1/trickplay/f/k/sheet-001.jpg?token=a"]}"""))
        if (number < 9 && (!split || part == parts)) putJsonObject("next_episode") {
            put("id", "e${number + 1}"); put("title", "Low Tide"); put("kind", "episode"); put("season_number", 1); put("episode_number", number + 1)
        }
    }

    /** Six tiles of one colour each, a shade apart. */
    private fun sheet(second: Boolean): ByteArray {
        val image = Bitmap.createBitmap(96, 36, Bitmap.Config.ARGB_8888)
        for (n in 0..5) android.graphics.Canvas(image).drawRect(android.graphics.Rect(n % 3 * 32, n / 3 * 18, n % 3 * 32 + 32, n / 3 * 18 + 18),
            android.graphics.Paint().apply { color = shade(if (second) n + 6 else n) })
        return java.io.ByteArrayOutputStream().also { image.compress(Bitmap.CompressFormat.JPEG, 100, it) }.toByteArray()
    }
    private fun shade(n: Int) = android.graphics.Color.rgb(20 + n * 20, 255 - n * 20, 128)

    private fun watch(first: String = "e1", list: List<Video> = emptyList()) {
        val client = OkHttpClient.Builder().addInterceptor { chain ->
            val request = chain.request()
            val path = request.url.encodedPath.substringAfter("/api/v1/")
            val host = request.url.host
            val status = refused[path] ?: refused[host] ?: 200
            if (path != "server/identity") {
                val body = request.body?.let { okio.Buffer().also(it::writeTo).readUtf8() }?.let { Json.parseToJsonElement(it).jsonObject }
                val at = body?.get("position_ms")?.jsonPrimitive?.content
                val session = body?.get("session_id")?.jsonPrimitive?.content
                calls += listOfNotNull(host.substringBefore('.'), path.removePrefix("playback/").removePrefix("items/"),
                    request.url.queryParameter("audio")?.let { "audio=$it" }, request.url.queryParameter("file_id"), request.url.queryParameter("part"), at, session, "still".takeIf { body?.get("moved")?.jsonPrimitive?.boolean == false }, "plain".takeIf { body?.toString() == PLAIN_CAPS }).joinToString(" ")
            }
            if (status == 0) throw IOException()
            if (path.startsWith("trickplay/")) {
                assertNull("a sheet has its own token", request.header("Authorization"))
                return@addInterceptor Response.Builder().request(request).protocol(Protocol.HTTP_1_1).code(status).message("").body(sheet(path.endsWith("1.jpg")).toResponseBody()).build()
            }
            val answer = when {
                path == "server/identity" -> """{"server_id":"test"}"""
                path == "playback/start" -> """{"session_id":"s${calls.count { " start " in it }}"}"""
                path.endsWith("/playback-info") -> plan(path.split("/")[1], request.url.queryParameter("audio")?.toInt() ?: 2, request.url.queryParameter("part")?.toInt() ?: 1).toString()
                else -> ""
            }
            Response.Builder().request(request).protocol(Protocol.HTTP_1_1).code(status).message("").body(answer.toResponseBody()).build()
        }.build()
        val store = RuntimeEnvironment.getApplication().getSharedPreferences("watch", 0)
        store.edit().putString("https://home.example.com",
            """{"identity":{"server_id":"test"},"addresses":{"lan":"https://home.example.com","public":"https://away.example.com"},"token":"t"}""").commit()
        val viewing = Viewing(Accounts(store, client), "https://home.example.com", Video(id = first, title = "High Tide", kind = "episode"),
            player, { ui.mainClock.currentTime }, list = list) { JsonObject(emptyMap()) }
        ui.setContent {
            val input = androidx.compose.ui.platform.LocalInputModeManager.current
            LaunchedEffect(Unit) { if (isTv) input.requestInputMode(androidx.compose.ui.input.InputMode.Keyboard) }
            MaterialTheme(darkColorScheme()) { Surface(Modifier.fillMaxSize()) { if (open) Screen(viewing, player) { closed = true } } }
        }
    }

    private fun until(what: String, check: () -> Boolean) = try { ui.waitUntil(10_000) { check() } }
        catch (e: ComposeTimeoutException) { throw AssertionError("$what: $calls", e) }
    private fun shown(text: String) = until("no “$text”") { ui.onAllNodesWithText(text).fetchSemanticsNodes().isNotEmpty() }
    private fun gone(text: String) = until("still “$text”") { ui.onAllNodesWithText(text).fetchSemanticsNodes().isEmpty() }
    private fun called(call: String) = until("no call “$call”") { call in calls }
    private fun move(ms: Long, ended: Boolean = false) = ui.runOnIdle { player.move(ms, ended) }
    private fun position() = ui.runOnIdle { player.currentPosition }
    /** A key as the remote sends it, to whatever has the focus. */
    private fun press(code: Int) {
        ui.runOnIdle { for (action in listOf(KeyEvent.ACTION_DOWN, KeyEvent.ACTION_UP)) ui.activity.dispatchKeyEvent(KeyEvent(action, code)) }
        ui.waitForIdle()
    }
    private fun picture(name: String) {
        val image = ui.runOnIdle { ui.activity.window.decorView.drawToBitmap() }
        File("build/$name-${BuildConfig.FLAVOR}.png").outputStream().use { image.compress(Bitmap.CompressFormat.PNG, 100, it) }
    }
    private fun find(label: String): View = ui.runOnIdle {
        fun look(view: View): View? = view.takeIf { (it as? android.widget.TextView)?.text == label }
            ?: (view as? ViewGroup)?.children?.firstNotNullOfOrNull(::look)
        requireNotNull(look(ui.activity.window.decorView)) { label }
    }

    @Test fun skipsTheIntroAndRollsIntoTheNextEpisode() {
        watch()
        shown("Skip Intro")
        called("home start 6000")
        picture("player-skip")
        ui.onNodeWithText("Skip Intro").performClick()
        gone("Skip Intro")
        assertEquals(15_000, position())
        move(80_000)
        shown("Starts in 9 s")
        ui.onNodeWithText("S1:E2 · Low Tide").assertIsDisplayed()
        picture("player-card")
        // Credits that run to the end count as watched.
        called("home start 0")
        val order = calls.filter { "playback-info" in it || "start" in it || "stopped" in it }
        assertEquals(listOf("home e1/playback-info", "home start 6000", "home stopped 100000 s1", "home e2/playback-info", "home start 0"), order)
        assertEquals("https://home.example.com/api/v1/stream/f2?a=2", player.opened.last().localConfiguration!!.uri.toString())
        assertFalse(closed)
    }

    @Test fun aFilmsPartsPlayOneAfterTheOther() {
        parts = 2; resume = 30_000
        watch()
        called("home start 30000")
        // Another sound, and another address, are of the part that plays.
        ui.runOnIdle { find("Audio").performClick() }
        shown("German · AAC")
        ui.onNodeWithText("German · AAC").performClick()
        until("no new stream") { player.opened.size == 2 }
        move(100_000, ended = true)
        shown("Starting part 2…")
        until("no part 2") { player.opened.size == 3 }
        called("home start 0")
        assertEquals("nothing to skip or count down to", 0, ui.onAllNodesWithText("Next episode").fetchSemanticsNodes().size)
        picture("player-part")
        move(42_000)
        ui.mainClock.advanceTimeBy(400)
        refused["home.example.com"] = 0
        ui.runOnIdle { player.fail(PlaybackException.ERROR_CODE_IO_NETWORK_CONNECTION_FAILED) }
        until("not reopened") { player.opened.size == 4 }
        assertEquals(42_000, position())
        assertEquals(listOf("home e1/playback-info", "home e1/playback-info audio=1 f1-1 1", "home stopped 100000 s1", "home e1/playback-info audio=1 f1-2 2", "away e1/playback-info audio=1 f1-2 2"),
            calls.filter { "playback-info" in it || "stopped" in it })
        move(100_000, ended = true)
        shown("S1:E2 · Low Tide")
        ui.onNodeWithText("Play now").performClick()
        until("no next episode") { "away e2/playback-info" in calls }
    }

    /** D189: also with autoplay off, and past what the server says follows. */
    @Test fun aPlaylistPlaysOnToItsEnd() {
        autoplay = false
        watch("e3", listOf(Video(id = "e3", title = "High Tide", kind = "episode"), Video(id = "e7", title = "Paper Moons", kind = "movie"),
            Video(id = "e1", title = "First Light", kind = "episode", seriesTitle = "Night Desk", seasonNumber = 1, episodeNumber = 1)))
        called("home start 0")
        move(80_000)
        shown("Next film")
        ui.onNodeWithText("Paper Moons").assertIsDisplayed()
        picture("player-list-film")
        ui.onNodeWithText("Play now").performClick()
        until("no film") { "home e7/playback-info" in calls }
        until("not open") { player.opened.size == 2 }
        // Another address keeps the place in the list.
        refused["home.example.com"] = 0
        ui.runOnIdle { player.fail(PlaybackException.ERROR_CODE_IO_NETWORK_CONNECTION_FAILED) }
        until("not reopened") { player.opened.size == 3 }
        move(80_000)
        shown("Next episode")
        ui.onNodeWithText("Night Desk · S1:E1 · First Light").assertIsDisplayed()
        picture("player-list-episode")
        ui.onNodeWithText("Play now").performClick()
        until("no last one") { player.opened.size == 4 }
        move(100_000, ended = true)
        until("still open") { closed }
        assertEquals(listOf("e3", "e7", "e7", "e1"), calls.filter { "playback-info" in it }.map { it.substringAfter(' ').substringBefore('/') })
    }

    @Test fun cancelStaysToTheEndThenCloses() {
        watch()
        called("home start 6000")
        move(80_000)
        shown("Cancel")
        ui.onNodeWithText("Cancel").performClick()
        shown("Skip Credits")
        move(100_000, ended = true)
        until("still open") { closed }
        assertEquals("the place is saved before the screen closes", "home stopped 100000 s1", calls.last())
    }

    @Test fun asksWhetherAnyoneIsWatchingAfterThreeEpisodes() {
        watch()
        for (episode in 1..3) {
            until("episode $episode") { player.opened.size == episode }
            move(100_000, ended = true)
        }
        until("episode 4") { player.opened.size == 4 }
        move(100_000, ended = true)
        shown("Still watching?")
        picture("player-asking")
        ui.mainClock.advanceTimeBy(60_000)
        assertEquals("it waits for an answer", 4, player.opened.size)
        ui.onNodeWithText("Keep watching").performClick()
        until("episode 5") { player.opened.size == 5 }
    }

    @Test fun anotherAudioTrackKeepsTheSessionAndAFailureKeepsTheStream() {
        watch()
        called("home start 6000")
        move(30_000)
        ui.runOnIdle { find("Audio").performClick() }
        shown("English · AAC (2)")
        File("build/player-audio-${BuildConfig.FLAVOR}.png").outputStream().use {
            org.robolectric.shadows.ShadowDialog.getLatestDialog().window!!.decorView.drawToBitmap().compress(Bitmap.CompressFormat.PNG, 100, it)
        }
        ui.onNodeWithText("German · AAC").performClick()
        until("no new stream") { player.opened.size == 2 }
        assertTrue("$calls", calls.containsAll(listOf("home progress 30000 s1", "home e1/playback-info audio=1")))
        assertEquals(30_000, position())
        assertTrue(ui.runOnIdle { player.playWhenReady })
        assertEquals("one play", 1, calls.count { " start " in it })

        refused["items/e1/playback-info"] = 500
        ui.runOnIdle { find("Audio").performClick() }
        shown("English · DTS")
        ui.onNodeWithText("English · DTS").performClick()
        shown("Could not change the audio track.")
        assertEquals(2, player.opened.size)
        assertTrue(ui.runOnIdle { player.playWhenReady })
        ui.onNodeWithText("Retry").assertDoesNotExist()
    }

    @Test fun aLostAddressGoesOnFromTheSamePlaceElsewhere() {
        watch()
        called("home start 6000")
        move(42_000)
        ui.mainClock.advanceTimeBy(400)
        refused["home.example.com"] = 0
        ui.runOnIdle { player.fail(PlaybackException.ERROR_CODE_IO_NETWORK_CONNECTION_FAILED) }
        until("not reopened") { player.opened.size == 2 }
        assertEquals("away.example.com", player.opened.last().localConfiguration!!.uri.host)
        assertEquals(42_000, position())
        refused["away.example.com"] = 0
        ui.runOnIdle { player.fail(PlaybackException.ERROR_CODE_IO_NETWORK_CONNECTION_FAILED) }
        shown("Retry")
        refused.clear()
        ui.onNodeWithText("Retry").performClick()
        until("not retried") { player.opened.size == 3 }
        assertEquals(42_000, position())
    }

    @Test fun aStreamTheDeviceCannotDecodeIsConvertedOnce() {
        watch()
        called("home start 6000")
        move(42_000)
        ui.mainClock.advanceTimeBy(400)
        ui.runOnIdle { player.fail(PlaybackException.ERROR_CODE_DECODING_FAILED) }
        until("not asked again") { player.opened.size == 2 }
        assertEquals(42_000, position())
        assertEquals(listOf("home e1/playback-info", "home e1/playback-info audio=2 plain"), calls.filter { "playback-info" in it })
        ui.runOnIdle { player.fail(PlaybackException.ERROR_CODE_DECODING_FAILED) }
        shown("Cannot play this stream (ERROR_CODE_DECODING_FAILED).")
        assertEquals("one play", 1, calls.count { " start " in it })
    }

    @Test fun aStreamTheServerEndedDuringAPauseGoesOn() {
        watch()
        called("home start 6000")
        fun refuse(opened: Int) {
            ui.mainClock.advanceTimeBy(400)
            ui.runOnIdle { player.fail(PlaybackException.ERROR_CODE_IO_BAD_HTTP_STATUS) }
            until("not reopened") { player.opened.size == opened }
        }
        fun host() = player.opened.last().localConfiguration!!.uri.host
        move(42_000)
        refuse(2)
        assertEquals("home.example.com" to 42_000L, host() to position())
        // A second pause before it got anywhere.
        ui.mainClock.advanceTimeBy(120_000)
        refuse(3)
        assertEquals("home.example.com" to 42_000L, host() to position())
        move(60_000)
        refuse(4)
        assertEquals("home.example.com" to 60_000L, host() to position())
        // No further on, at once: that address doesn't have it.
        refuse(5)
        assertEquals("away.example.com" to 60_000L, host() to position())
        assertEquals("one play", 1, calls.count { " start " in it })
    }

    @Test fun anAdminStopEndsItWithoutTryingAnotherAddress() {
        watch()
        called("home start 6000")
        refused["playback/progress"] = 409
        ui.runOnIdle { player.fail(PlaybackException.ERROR_CODE_IO_BAD_HTTP_STATUS) }
        shown("Playback was stopped by an administrator.")
        assertEquals(1, player.opened.size)
        assertTrue("$calls", calls.none { "stopped" in it })
    }

    @Test fun aPausedFilmLeavesItsPlaceAlone() {
        watch()
        called("home start 6000")
        move(42_000)
        ui.runOnIdle { player.pause() }
        called("home progress 42000 s1")
        // Another device goes on from there, and this one is closed much later.
        calls.clear()
        ui.mainClock.advanceTimeBy(60_000)
        called("home progress 42000 s1 still")
        ui.runOnIdle { open = false }
        called("home stopped 42000 s1 still")
        assertTrue("$calls", calls.all { it.endsWith(" still") })
    }

    @Test fun theCountdownWaitsForTheStream() {
        player.ready = false
        resume = 85_000
        watch()
        shown("Starts in 10 s")
        ui.mainClock.advanceTimeBy(30_000)
        assertEquals("$calls", 1, player.opened.size)
        move(85_000)
        until("no next episode") { player.opened.size == 2 }
    }

    @Test fun leavingBeforePlaybackCountsNoPlay() {
        player.ready = false
        watch()
        until("not opened") { player.opened.size == 1 }
        ui.mainClock.advanceTimeBy(15_000)
        ui.runOnIdle { open = false }
        ui.waitForIdle()
        assertEquals(listOf("home e1/playback-info"), calls.toList())
    }

    @androidx.annotation.OptIn(androidx.media3.common.util.UnstableApi::class)
    @Test fun aWholeFilePlaysTheChosenTrack() {
        kind = "file"
        player.tracks = Tracks(listOf("de", "en", "en", "en").mapIndexed { i, language ->
            Tracks.Group(TrackGroup("$i", Format.Builder().setId("$i").setSampleMimeType(MimeTypes.AUDIO_AAC).setLanguage(language).build()),
                false, intArrayOf(C.FORMAT_HANDLED), booleanArrayOf(i == 0))
        })
        watch()
        until("wrong track") { player.currentTracks.groups.map { it.isSelected } == listOf(false, true, false, false) }
        ui.runOnIdle { find("Audio").performClick() }
        shown("German · AAC")
        ui.onNode(isSelected()).assertTextContains("English · AAC")
    }

    @Test fun pictureInPictureShowsOnlyTheVideo() {
        assumeFalse(isTv)
        shadowOf(ui.activity.packageManager).setSystemFeature(PackageManager.FEATURE_PICTURE_IN_PICTURE, true)
        watch()
        shown("Skip Intro")
        val config = ui.activity.resources.configuration
        ui.runOnUiThread { ui.activity.onPictureInPictureModeChanged(true, config) }
        gone("Skip Intro")
        ui.onNodeWithText("Back").assertDoesNotExist()
        assertTrue(ui.runOnIdle { player.playWhenReady })
        ui.runOnUiThread { ui.activity.onPictureInPictureModeChanged(false, config) }
        shown("Skip Intro")
    }

    @Test fun nothingStartsWhileTheAppIsAway() {
        watch()
        called("home start 6000")
        move(100_000, ended = true)
        shown("Play now")
        ui.activityRule.scenario.moveToState(androidx.lifecycle.Lifecycle.State.CREATED)
        ui.mainClock.advanceTimeBy(30_000)
        assertEquals(1, player.opened.size)
        assertFalse(player.playWhenReady)
    }

    @Test @Config(qualifiers = "w960dp-h540dp-land-mdpi")
    fun theRemoteReachesSkipAndTheCard() {
        assumeTrue(isTv)
        watch()
        shown("Skip Intro")
        until("Skip has no focus") { ui.onAllNodes(hasText("Skip Intro") and isFocused()).fetchSemanticsNodes().isNotEmpty() }
        picture("tv-player-skip")
        press(KeyEvent.KEYCODE_MEDIA_PLAY_PAUSE)
        assertFalse("the remote's own buttons still work", ui.runOnIdle { player.playWhenReady })
        press(KeyEvent.KEYCODE_MEDIA_PLAY_PAUSE)
        repeat(12) { shadowOf(Looper.getMainLooper()).idleFor(java.time.Duration.ofSeconds(1)) } // The player's controls go away.
        until("Skip lost focus") { ui.onAllNodes(hasText("Skip Intro") and isFocused()).fetchSemanticsNodes().isNotEmpty() }
        press(KeyEvent.KEYCODE_DPAD_CENTER)
        gone("Skip Intro")
        assertEquals(15_000, position())
        move(100_000, ended = true)
        until("the card has no focus") { ui.onAllNodes(hasText("Play now") and isFocused()).fetchSemanticsNodes().isNotEmpty() }
        picture("tv-player-card")
        press(KeyEvent.KEYCODE_DPAD_RIGHT)
        ui.onNodeWithText("Cancel").assertIsFocused()
        press(KeyEvent.KEYCODE_DPAD_LEFT)
        press(KeyEvent.KEYCODE_DPAD_CENTER)
        until("no next episode") { player.opened.size == 2 }
    }

    @androidx.annotation.OptIn(androidx.media3.common.util.UnstableApi::class)
    @Test fun aStreamStillBeingMadeIsWaitedFor() {
        val waits = WaitForStream()
        val spec = DataSpec(android.net.Uri.parse("https://home.example.com/playlist.m3u8"))
        fun delay(error: IOException, count: Int, type: Int = C.DATA_TYPE_MANIFEST) =
            waits.getRetryDelayMsFor(LoadErrorInfo(LoadEventInfo(1, spec, 0), MediaLoadData(type), error, count))
        fun status(code: Int) = HttpDataSource.InvalidResponseCodeException(code, null, null, emptyMap(), spec, byteArrayOf())
        assertEquals(1_000, delay(status(503), 1))
        assertEquals(1_000, delay(status(503), 120))
        assertEquals(C.TIME_UNSET, delay(status(503), 121))
        assertEquals("other failures move on after three tries", C.TIME_UNSET, delay(status(500), 4))
        assertNotEquals(C.TIME_UNSET, delay(status(500), 3))
    }

    /** D90: the sheets hold tiles 0 to 5 and 6 to 9, one for every ten seconds. */
    @Test fun theTimeBarShowsThePictureItIsMovedTo() {
        watch()
        called("home start 6000")
        val bar = ui.activity.findViewById<androidx.media3.ui.DefaultTimeBar>(androidx.media3.ui.R.id.exo_progress)
        ui.runOnIdle { (generateSequence<Any>(bar) { (it as View).parent }.first { it is androidx.media3.ui.PlayerView } as androidx.media3.ui.PlayerView).showController() }
        ui.mainClock.advanceTimeBy(1_000)
        until("no time bar") { bar.width > 0 && bar.isShown }
        fun seen(time: String, tile: Int) {
            until("no picture at $time but ${ui.onAllNodes(hasContentDescription("Picture at", substring = true)).fetchSemanticsNodes().map { it.config }}") { ui.onAllNodesWithContentDescription("Picture at $time").fetchSemanticsNodes().isNotEmpty() }
            until("not tile $tile") {
                val place = ui.onNodeWithContentDescription("Picture at $time").fetchSemanticsNode().boundsInWindow.center
                val at = ui.runOnIdle { ui.activity.window.decorView.drawToBitmap() }.getPixel(place.x.toInt(), place.y.toInt())
                val want = shade(tile)
                listOf(android.graphics.Color.red(at) - android.graphics.Color.red(want), android.graphics.Color.green(at) - android.graphics.Color.green(want)).all { kotlin.math.abs(it) < 8 }
            }
        }
        if (isTv) {
            ui.runOnIdle { player.move(30_000); bar.setKeyTimeIncrement(10_000); bar.requestFocus() }
            ui.mainClock.advanceTimeBy(1_000)
            ui.runOnIdle { bar.setPosition(30_000) }
            repeat(4) { press(KeyEvent.KEYCODE_DPAD_RIGHT) }
            seen("1:10", 7)
            ui.runOnIdle { (bar.rootView.findViewById<View>(androidx.media3.ui.R.id.exo_controller) as androidx.media3.ui.PlayerControlView).show(); bar.requestFocus() }
            ui.mainClock.advanceTimeBy(500)
            press(KeyEvent.KEYCODE_DPAD_RIGHT)
            ui.mainClock.advanceTimeByFrame()
            picture("player-thumbnail")
            press(KeyEvent.KEYCODE_DPAD_CENTER)
        } else {
            var began = 0L
            fun touch(action: Int, part: Float) = ui.runOnIdle {
                val now = android.os.SystemClock.uptimeMillis().also { if (action == MotionEvent.ACTION_DOWN) began = it }
                MotionEvent.obtain(began, now, action, bar.width * part, bar.height / 2f, 0).let { bar.dispatchTouchEvent(it); it.recycle() }
            }
            touch(MotionEvent.ACTION_DOWN, .45f)
            seen("0:44", 4)
            touch(MotionEvent.ACTION_MOVE, .75f)
            seen("1:15", 7)
            picture("player-thumbnail")
            touch(MotionEvent.ACTION_MOVE, 1f)
            seen("1:40", 9)
            touch(MotionEvent.ACTION_UP, 1f)
            until("the picture stays") { ui.onAllNodes(hasContentDescription("Picture at", substring = true)).fetchSemanticsNodes().isEmpty() }
            touch(MotionEvent.ACTION_DOWN, .45f)
            seen("0:44", 4)
            touch(MotionEvent.ACTION_UP, .45f)
        }
        until("the picture stays") { ui.onAllNodes(hasContentDescription("Picture at", substring = true)).fetchSemanticsNodes().isEmpty() }
        assertEquals("a sheet is loaded once", 2, calls.count { "trickplay" in it })
    }
}
