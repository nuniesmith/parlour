package org.parlour.phone

import android.content.pm.PackageManager
import android.graphics.Bitmap
import android.os.Looper
import android.view.KeyEvent
import androidx.activity.ComponentActivity
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.*
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.core.view.drawToBitmap
import androidx.lifecycle.Lifecycle
import androidx.media3.common.*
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
import parlour.api.Channel
import java.io.ByteArrayOutputStream
import java.io.File
import java.io.IOException
import java.time.*
import java.util.concurrent.CopyOnWriteArrayList

/** Live TV, its guide and radio over a stand-in decoder. */
@androidx.annotation.OptIn(androidx.media3.common.util.UnstableApi::class)
@OptIn(ExperimentalTestApi::class, kotlinx.coroutines.ExperimentalCoroutinesApi::class, androidx.compose.ui.ExperimentalComposeUiApi::class)
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34], qualifiers = "w390dp-h820dp-xhdpi")
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class TelevisionTest {
    @get:Rule val ui = createAndroidComposeRule<ComponentActivity>(kotlinx.coroutines.test.StandardTestDispatcher())

    private val calls = CopyOnWriteArrayList<String>()
    /** Paths the server refuses: status and its reason. Without a reason a proxy
     *  answers for it, and at 0 nothing does. */
    private val refused = mutableMapOf<String, Pair<Int, String?>>()
    private val starred = mutableSetOf<String>()

    private var decoder = Screenless()
    private val listening by lazy { Listening(RuntimeEnvironment.getApplication()) { Screenless().also { decoder = it } } }

    private val picture = ByteArrayOutputStream().also { out ->
        Bitmap.createBitmap(120, 80, Bitmap.Config.ARGB_8888).also { it.eraseColor(0xff2e5a7a.toInt()) }.compress(Bitmap.CompressFormat.PNG, 100, out)
    }.toByteArray()

    /** Five to ten minutes ago, so that nothing on now ends during a test. */
    private val base = Instant.ofEpochMilli(System.currentTimeMillis() / 300_000 * 300_000 - 300_000)
    private fun programme(id: String, title: String, from: Long, to: Long, more: String = "") =
        """{"id":"$id","title":"$title","starts_at":"${base.plusSeconds(from * 60)}","ends_at":"${base.plusSeconds(to * 60)}"$more}"""
    private val tides = programme("a0", "Morning Tides", 0, 30)
    private val report = programme("a1", "Harbour Report", 30, 60)
    private val road = programme("b0", "The Salt Road", -30, 120)
    private val crabs = programme("d0", "Crab Club", 0, 60)

    private fun channel(id: String, more: String = "") = when (id) {
        "a" -> """{"id":"a","number":"101","name":"Harbour News","group":"News","has_guide":true,"logo_url":"/api/v1/livetv/channels/a/logo","now":$tides,"next":$report$more}"""
        "b" -> """{"id":"b","number":"102","name":"Little Boats","group":"Family","has_guide":true,"now":$road$more}"""
        "c" -> """{"id":"c","number":"103","name":"Night Films","group":"Family","has_guide":false$more}"""
        else -> """{"id":"d","number":"104","name":"Pier","group":"Family","has_guide":true,"now":$crabs$more}"""
    }
    private fun station(id: String, name: String, group: String) =
        """{"id":"$id","name":"$name","group":"$group","favourite":${id in starred}${if (id == "h") ""","logo_url":"/api/v1/livetv/channels/h/logo","now_playing":{"title":"First Light"}""" else ""}}"""
    private fun stations() = "[${station("h", "Harbour FM", "Coast")},${station("n", "Night Radio", "Late")},${station("k", "Kelp Classical", "Coast")}]"

    private fun answer(request: Request): String {
        val path = request.url.encodedPath.substringAfter("/api/v1/")
        return when {
            path == "server/identity" -> """{"server_id":"test"}"""
            path == "profiles" -> """[{"id":"p","name":"Alex","has_pin":false}]"""
            path == "auth/me" -> """{"active_profile":{"id":"p","name":"Alex","has_pin":false}}"""
            path == "feedback" -> "{}"
            path.startsWith("recommendations") || path.startsWith("requests") -> "[]"
            path == "home" -> """{"libraries":[{"name":"Live TV","id":"t","kind":"livetv"},{"name":"Radio","id":"r","kind":"radio"},{"name":"Books","id":"b","kind":"audiobooks"}]}"""
            path == "audiobooks/home" -> """{"continue_listening":[$book],"recently_added":[],"continue_series":[],"recent_series":[],"newest_authors":[]}"""
            path == "audiobooks/x" -> book
            path == "podcasts/transcript-search" -> "[]"
            path == "search" -> """{"items":[],"channels":[${channel("a")}],"stations":[${station("n", "Night Radio", "Late")}]}"""
            path == "livetv/channels" -> "[${channel("a")},${channel("b")},${channel("c")},${channel("d")}]"
            path == "livetv/on-now" -> "[${channel("a")},${channel("b")},${channel("d")}]"
            path == "livetv/guide" -> {
                val later = Instant.parse(request.url.queryParameter("from")!!).isAfter(Instant.now())
                val a = if (later) programme("a9", "Tomorrow’s Tides", 1440, 1500) else "$tides,$report,${programme("a2", "Weather at Sea", 60, 120)}"
                """{"last_end":"${LocalDate.now().plusDays(2).atStartOfDay(ZoneId.systemDefault()).toInstant().minusSeconds(3600)}","channels":[${channel("a", ""","programmes":[$a]""")},
                    ${channel("b", ""","programmes":[${if (later) "" else "$road,${programme("b1", "Fog", 120, 180)}"}]""")},${channel("c", ""","programmes":[]""")},
                    ${channel("d", ""","programmes":[${if (later) "" else "$crabs,${programme("d1", "Bedtime", 60, 150)}"}]""")}]}"""
            }
            path == "livetv/programmes/a0" -> tides.dropLast(1) + ""","episode":"S1 E4","subtitle":"Slack water","categories":["News"],"description":"What happened on the water today."}"""
            path == "livetv/programmes/a1" -> report
            path == "livetv/programmes/d1" -> programme("d1", "Bedtime", 60, 150)
            path.endsWith("/playback-info") -> path.split("/")[2].let { """{"channel_id":"$it","stream_url":"/api/v1/live/$it.m3u8"}""" }
            path.startsWith("livetv/channels/") -> when (path.substringAfterLast('/')) {
                "a" -> channel("a", ""","up":${channel("b")},"down":${channel("d")}"""); "b" -> channel("b", ""","up":${channel("c")},"down":${channel("a")}""")
                "c" -> channel("c", ""","up":${channel("d")},"down":${channel("b")}"""); else -> channel("d", ""","up":${channel("a")},"down":${channel("c")}""") }
            path == "radio/stations" -> stations()
            path.endsWith("/now-playing") -> """{"title":"Second Song"}"""
            path.endsWith("/favourite") -> { val id = path.split("/")[2]; if (request.method == "PUT") starred += id else starred -= id; "" }
            path == "playback/start" -> """{"session_id":"s${calls.count { it.startsWith("start ") }}"}"""
            else -> "{}"
        }
    }
    private val book = """{"id":"x","library_id":"b","title":"Tidewater","authors":["Mara Finch"],"narrators":[],"series":[],"duration_ms":60000,"progress":{"position_ms":0,"finished":false},
        "tracks":[{"index":0,"start_ms":0,"duration_ms":60000,"stream_url":"/api/v1/x/one"}],"chapters":[]}"""

    private val client = OkHttpClient.Builder().addInterceptor(noPhone).addInterceptor { chain ->
        val request = chain.request()
        val path = request.url.encodedPath.substringAfter("/api/v1/")
        val sent = request.body?.let { okio.Buffer().also(it::writeTo).readUtf8() }?.takeIf { it.startsWith("{") }?.let { Json.parseToJsonElement(it).jsonObject }
        calls += if (path.startsWith("playback/")) listOfNotNull(path.removePrefix("playback/"), sent?.get("channel_id")?.jsonPrimitive?.content, sent?.get("session_id")?.jsonPrimitive?.content).joinToString(" ")
            else if (path.endsWith("/playback-info")) "tune ${path.split("/")[2]} ${request.url.query}"
            else (if (request.method == "GET") "" else request.method + " ") + path + request.url.query?.let { "?$it" }.orEmpty()
        val refusal = refused[path]
        if (refusal?.first == 0) throw IOException()
        val body = if (refusal != null) (refusal.second?.let { """{"error":{"code":"x","message":"$it"}}""" } ?: "<html>").toResponseBody()
            else if (path.endsWith("/logo")) picture.toResponseBody() else answer(request).toResponseBody()
        Response.Builder().request(request).protocol(Protocol.HTTP_1_1).code(refusal?.first ?: 200).message("").body(body).build()
    }.build()

    private fun content(screen: @Composable () -> Unit) {
        androidx.test.platform.app.InstrumentationRegistry.getInstrumentation().setInTouchMode(!isTv)
        ui.setContent {
            val input = androidx.compose.ui.platform.LocalInputModeManager.current
            LaunchedEffect(Unit) { if (isTv) input.requestInputMode(androidx.compose.ui.input.InputMode.Keyboard) }
            screen()
        }
    }

    private fun start() {
        val store = RuntimeEnvironment.getApplication().getSharedPreferences("television", 0)
        store.edit().putString("https://home.example.com", """{"identity":{"server_id":"test"},"addresses":{},"token":"t","admin":false}""").commit()
        content { ParlourPhone(Accounts(store, client), listening) }
        click("home.example.com")
        click("Alex")
        shown("Radio")
    }

    // The TV screen alone, with a player the test moves.
    private val screen by lazy { Screenless() }
    private var exits = 0
    private fun television() {
        val cast = Broadcast(Connection("https://home.example.com", "t", client), Channel("a", "Harbour News", number = "101"), screen) { ui.mainClock.currentTime }
        content { MaterialTheme(darkColorScheme()) { Surface(Modifier.fillMaxSize()) { Television(cast, screen) { exits++ } } } }
    }
    private fun on(id: String, times: Int = 1) = until("not on $id: ${screen.opened.map { it.localConfiguration?.uri }}") {
        ui.runOnIdle { screen.opened.size == times && screen.opened.last().localConfiguration!!.uri.toString() == "https://home.example.com/api/v1/live/$id.m3u8" }
    }

    @After fun quiet() { ui.runOnIdle { listening.close() } }

    private fun until(what: String, check: () -> Boolean) = try { ui.waitUntil(10_000) { ui.waitForIdle(); check() } }
        catch (e: ComposeTimeoutException) { throw AssertionError("$what: $calls", e) }
    private fun shown(text: String, part: Boolean = false) = until("no “$text”") { ui.onAllNodesWithText(text, part).fetchSemanticsNodes().isNotEmpty() }
    private fun gone(text: String) = until("still “$text”") { ui.onAllNodesWithText(text).fetchSemanticsNodes().isEmpty() }
    private fun click(text: String) { shown(text); ui.onAllNodesWithText(text).onFirst().performSemanticsAction(SemanticsActions.OnClick) }
    private fun called(call: String) = until("no “$call”") { call in calls }
    private fun focused(text: String) = until("“$text” has no focus, but ${ui.onAllNodes(isFocused()).fetchSemanticsNodes().map { it.config.getOrNull(SemanticsProperties.Text) }}") {
        ui.onAllNodes(isFocused() and (hasText(text) or hasAnyDescendant(hasText(text)))).fetchSemanticsNodes().isNotEmpty()
    }
    private fun press(vararg codes: Int) = codes.forEach { code ->
        ui.runOnIdle { for (action in listOf(KeyEvent.ACTION_DOWN, KeyEvent.ACTION_UP)) ui.activity.dispatchKeyEvent(KeyEvent(action, code)) }
        ui.waitForIdle()
    }
    private fun back() = ui.runOnIdle { ui.activity.onBackPressedDispatcher.onBackPressed() }
    private fun later(seconds: Long) { shadowOf(Looper.getMainLooper()).idleFor(Duration.ofSeconds(seconds)); ui.waitForIdle() }
    private fun picture(name: String) {
        repeat(5) { ui.waitForIdle(); Thread.sleep(50); ui.mainClock.advanceTimeByFrame() }
        val image = ui.runOnIdle { ui.activity.window.decorView.drawToBitmap() }
        File("build/$name-${BuildConfig.FLAVOR}.png").outputStream().use { image.compress(Bitmap.CompressFormat.PNG, 100, it) }
    }

    @Test fun channelsLeadToTheGuideAndAProgramme() {
        assumeFalse(isTv)
        start()
        // Home has what is on, a tap away.
        shown("The Salt Road")
        shown("102 Little Boats")
        picture("home-on-now")
        click("Live TV")
        shown("103 Night Films")
        shown("Morning Tides")
        shown("No guide information")
        picture("live-channels")
        click("All groups")
        click("News")
        gone("102 Little Boats")
        click("News")
        click("All groups")
        click("Guide")
        shown("Crab Club")
        picture("live-guide")
        click("Tomorrow")
        shown("Tomorrow’s Tides")
        shown("Nothing listed")
        val midnight = LocalDate.now().plusDays(1).atStartOfDay(ZoneId.systemDefault()).toInstant()
        assertTrue("$calls", calls.any { it.startsWith("livetv/guide?library=t&from=$midnight&to=") })
        click("Today")
        click("Morning Tides")
        shown("What happened on the water today.")
        shown("S1 E4 · Slack water")
        shown("On now")
        picture("live-programme")
        back()
        // Not on yet: Watch says it is the channel that opens.
        click("Harbour Report")
        shown("Watch 101 Harbour News now")
    }

    @Test fun whatIsOnNowIsAskedForWhileHomeIsSeen() {
        start()
        shown("The Salt Road")
        fun asked() = calls.count { it == "livetv/on-now" }
        assertEquals(1, asked())
        ui.mainClock.advanceTimeBy(61_000)
        until("not asked again") { asked() == 2 }
        ui.activityRule.scenario.moveToState(Lifecycle.State.CREATED)
        ui.mainClock.advanceTimeBy(300_000)
        assertEquals("nobody sees it", 2, asked())
        ui.activityRule.scenario.moveToState(Lifecycle.State.RESUMED)
        until("not asked on return") { asked() == 3 }
    }

    @Test @Config(qualifiers = "w820dp-h390dp-land-xhdpi") fun aChannelPlaysAndChangesWithoutKeepingTheOldOne() {
        assumeFalse(isTv)
        television()
        on("a")
        called("tune a client=android")
        called("start a")
        shown("Morning Tides")
        shown("Next · ", part = true)
        picture("live-player")
        ui.mainClock.advanceTimeBy(7_000)
        gone("Back")
        ui.onNode(hasClickAction()).performClick()
        shown("Back")
        ui.onNodeWithContentDescription("Channel up").performClick()
        on("b", 2)
        called("start b")
        called("stopped a s1")
        shown("102 Little Boats")
        ui.onNodeWithContentDescription("Channel down").performClick()
        on("a", 3)
        click("Back")
        assertEquals(1, exits)
    }

    @Test @Config(qualifiers = "w820dp-h390dp-land-xhdpi") fun aRefusalSaysWhyAndTheNextChannelIsOneTapAway() {
        refused["livetv/channels/a/playback-info"] = 503 to "Every tuner is in use."
        television()
        shown("Every tuner is in use.")
        picture("live-refused")
        assertTrue(screen.opened.isEmpty())
        click("Next channel: 102 Little Boats")
        on("b")
        gone("Every tuner is in use.")
    }

    @Test @Config(qualifiers = "w820dp-h390dp-land-xhdpi") fun aTrackThisDeviceCannotDecodeIsConvertedOrNamed() {
        fun track(mime: String, support: Int) = Tracks.Group(TrackGroup(mime, Format.Builder().setSampleMimeType(mime).build()), false, intArrayOf(support), booleanArrayOf(false))
        screen.tracks = Tracks(listOf(track(MimeTypes.VIDEO_MPEG2, C.FORMAT_UNSUPPORTED_SUBTYPE), track(MimeTypes.AUDIO_AAC, C.FORMAT_HANDLED)))
        television()
        // This player finds the same track in the converted channel.
        shown("This channel's video is MPEG-2, which this device can't decode.")
        assertEquals(1, calls.count { it.startsWith("tune a") && it.endsWith("&convert=true") })
        assertFalse(ui.runOnIdle { screen.isPlaying })
        later(30)
        assertFalse("nobody is watching it: $calls", calls.any { it.startsWith("progress") })
        screen.tracks = Tracks(listOf(track(MimeTypes.VIDEO_H264, C.FORMAT_HANDLED), track(MimeTypes.AUDIO_AC3, C.FORMAT_UNSUPPORTED_SUBTYPE)))
        click("Next channel: 102 Little Boats")
        shown("This channel's sound is AC-3 (Dolby Digital), which this device can't decode.")
        screen.tracks = Tracks.EMPTY
        click("Try again")
        until("not playing") { ui.runOnIdle { screen.isPlaying } }
        gone("This channel's sound is AC-3 (Dolby Digital), which this device can't decode.")
    }

    @Test @Config(qualifiers = "w820dp-h390dp-land-xhdpi") fun aStreamThatStopsIsAskedForOnceMore() {
        television()
        called("start a")
        ui.runOnIdle { screen.fail(PlaybackException.ERROR_CODE_BEHIND_LIVE_WINDOW) }
        until("not joined again") { ui.runOnIdle { screen.isPlaying } }
        assertEquals("the same stream", 1, screen.opened.size)
        ui.runOnIdle { screen.fail(PlaybackException.ERROR_CODE_IO_BAD_HTTP_STATUS) }
        on("a", 2)
        ui.runOnIdle { screen.fail(PlaybackException.ERROR_CODE_IO_BAD_HTTP_STATUS) }
        shown("It stopped playing.")
        assertEquals(2, screen.opened.size)
    }

    @Test @Config(qualifiers = "w820dp-h390dp-land-xhdpi") fun aChannelComesBackWithItsServer() {
        val info = "livetv/channels/a/playback-info"
        fun asked(times: Int) = until("not asked $times times") { later(1); calls.count { it.startsWith("tune a") } == times }
        television()
        called("start a")
        // Nothing answers while it starts again, and then the proxy in front of it does.
        refused[info] = 0 to null
        ui.runOnIdle { screen.fail(PlaybackException.ERROR_CODE_IO_BAD_HTTP_STATUS) }
        asked(2)
        refused[info] = 502 to null
        asked(3)
        ui.onNodeWithText("Try again").assertDoesNotExist()
        refused -= info
        asked(4)
        on("a", 2)
    }

    @Test @Config(qualifiers = "w820dp-h390dp-land-xhdpi") fun aStreamThatStallsIsAskedForAgain() {
        screen.ready = false
        television()
        on("a")
        later(19)
        assertEquals(1, screen.opened.size)
        later(2)
        on("a", 2)
    }

    @Test @Config(qualifiers = "w820dp-h390dp-land-xhdpi") fun anAdminStopStaysStopped() {
        television()
        called("start a")
        refused["playback/progress"] = 409 to "stopped"
        later(11)
        shown("An administrator stopped this.")
        assertFalse(ui.runOnIdle { screen.isPlaying })
        assertEquals(1, screen.opened.size)
    }

    @Test @Config(qualifiers = "w820dp-h390dp-land-xhdpi") fun leavingTheAppFreesTheChannelAndComingBackTunesIn() {
        television()
        called("start a")
        ui.activityRule.scenario.moveToState(Lifecycle.State.CREATED)
        called("stopped a s1")
        assertFalse(screen.isPlaying)
        ui.activityRule.scenario.moveToState(Lifecycle.State.RESUMED)
        on("a", 2)
    }

    @Test @Config(qualifiers = "w820dp-h390dp-land-xhdpi") fun aLongPauseGoesOnLive() {
        television()
        called("start a")
        fun pause() { if (isTv) press(KeyEvent.KEYCODE_MEDIA_PLAY_PAUSE) else click(if (screen.playWhenReady) "Pause" else "Play"); ui.waitForIdle() }
        pause()
        assertFalse(ui.runOnIdle { screen.playWhenReady })
        ui.runOnIdle { screen.move(9_000) }
        ui.mainClock.advanceTimeBy(10_000)
        pause()
        assertEquals("a short one goes on from there", 9_000, ui.runOnIdle { screen.currentPosition })
        pause()
        ui.mainClock.advanceTimeBy(21_000)
        pause()
        assertNotEquals(9_000, ui.runOnIdle { screen.currentPosition })
        assertTrue(ui.runOnIdle { screen.playWhenReady })
    }

    @Test @Config(qualifiers = "w820dp-h390dp-land-xhdpi") fun pictureInPictureShowsOnlyThePicture() {
        assumeFalse(isTv)
        shadowOf(ui.activity.packageManager).setSystemFeature(PackageManager.FEATURE_PICTURE_IN_PICTURE, true)
        television()
        called("start a")
        shown("Back")
        ui.runOnUiThread { ui.activity.onPictureInPictureModeChanged(true, ui.activity.resources.configuration) }
        gone("Back")
        gone("101 Harbour News")
        assertTrue(ui.runOnIdle { screen.isPlaying })
    }

    private fun tuned(id: String) = until("not tuned to $id") { ui.runOnIdle { decoder.playWhenReady && decoder.opened.lastOrNull()?.localConfiguration?.uri.toString().endsWith("/live/$id.m3u8") } }

    @Test fun aStationPlaysOnWithItsNotification() {
        start()
        click("Radio")
        shown("Harbour FM")
        shown("♪ First Light")
        click("Harbour FM")
        tuned("h")
        called("start h")
        shown("♪ Second Song")
        picture("live-radio")
        val service = Robolectric.buildService(ListeningService::class.java).create()
        val remote = service.get().sessions.single().player
        ui.runOnIdle {
            assertTrue(remote.isPlaying)
            assertEquals("Second Song", remote.mediaMetadata.title.toString())
            assertEquals("Harbour FM", remote.mediaMetadata.artist.toString())
            assertFalse("nothing to skip", remote.isCommandAvailable(Player.COMMAND_SEEK_BACK))
            remote.pause()
        }
        called("stopped h s1")
        shown("Stopped")
        assertEquals("the stream is let go of", Player.STATE_IDLE, ui.runOnIdle { decoder.playbackState })
        ui.runOnIdle { remote.play() }
        until("not tuned again") { ui.runOnIdle { decoder.opened.size == 2 && decoder.playWhenReady } }
        // Another station takes its place.
        click("Night Radio")
        called("start n")
        tuned("n")
        ui.onNodeWithContentDescription("Close the player").performSemanticsAction(SemanticsActions.OnClick)
        called("stopped n s3")
        until("still open") { ui.runOnIdle { listening.radio == null } }
    }

    @Test fun oneBookOrStationAtATime() {
        start()
        click("Radio")
        click("Harbour FM")
        tuned("h")
        back()
        click("Tidewater")
        click("Play")
        until("no book") { ui.runOnIdle { listening.radio == null && listening.player?.playing == true } }
        called("stopped h s1")
        back()
        click("Radio")
        click("Night Radio")
        tuned("n")
        ui.runOnIdle { assertNull(listening.player); listening.rest() }
        shown("Stopped")
        called("stopped n s2")
    }

    @Test fun favouritesComeFirst() {
        assumeFalse(isTv)
        start()
        click("Radio")
        shown("All stations")
        gone("Favourites")
        ui.onNodeWithContentDescription("Favourite Night Radio").performClick()
        called("PUT radio/stations/n/favourite")
        shown("Favourites")
        assertEquals(2, ui.onAllNodesWithText("Night Radio").fetchSemanticsNodes().size)
        picture("live-favourites")
        ui.onAllNodesWithContentDescription("Favourite Night Radio").onFirst().performClick()
        called("DELETE radio/stations/n/favourite")
        gone("Favourites")
    }

    @Test fun searchFindsChannelsAndStations() {
        assumeFalse(isTv)
        start()
        click("Search")
        ui.onNode(hasSetTextAction()).performTextInput("night")
        shown("Live TV")
        shown("101 Harbour News")
        shown("Radio")
        picture("live-search")
        click("Night Radio")
        tuned("n")
        back() // A field left with the focus keeps the next test from starting.
        shown("Radio")
    }

    private val up = KeyEvent.KEYCODE_DPAD_UP
    private val down = KeyEvent.KEYCODE_DPAD_DOWN
    private val left = KeyEvent.KEYCODE_DPAD_LEFT
    private val right = KeyEvent.KEYCODE_DPAD_RIGHT
    private val select = KeyEvent.KEYCODE_DPAD_CENTER

    @Test @Config(qualifiers = "w960dp-h540dp-land-mdpi") fun theRemoteWalksTheGuideInTime() {
        assumeTrue(isTv)
        start()
        focused("Live TV")
        press(select)
        focused("Channels")
        shown("101 Harbour News")
        picture("live-channels")
        press(down)
        focused("101 Harbour News")
        press(down)
        focused("102 Little Boats")
        press(up, up)
        focused("All groups")
        press(left)
        focused("Guide")
        press(select)
        shown("Crab Club")
        press(down)
        focused("Tomorrow")
        press(left)
        focused("Today")
        press(down)
        focused("101 Harbour News")
        press(right)
        focused("Morning Tides")
        press(right)
        focused("Harbour Report")
        picture("live-guide")
        press(down)
        focused("The Salt Road")
        press(down)
        focused("103 Night Films")
        press(down)
        focused("104 Pier")
        press(right)
        focused("Crab Club")
        press(right)
        focused("Bedtime")
        press(select)
        focused("Watch 104 Pier now")
        picture("live-programme")
        back()
        focused("Bedtime")
    }

    @Test @Config(qualifiers = "w960dp-h540dp-land-mdpi") fun theRemoteChangesChannelAndPauses() {
        assumeTrue(isTv)
        television()
        called("start a")
        picture("live-player")
        press(up)
        on("b", 2)
        called("start b")
        press(down)
        on("a", 3)
        called("start a")
        press(select)
        shown("Paused")
        // Held down, it repeats.
        ui.runOnIdle { for (i in 0..3) ui.activity.dispatchKeyEvent(KeyEvent(0, 0, KeyEvent.ACTION_DOWN, select, i)); ui.activity.dispatchKeyEvent(KeyEvent(KeyEvent.ACTION_UP, select)) }
        gone("Paused")
        refused["livetv/channels/b/playback-info"] = 503 to "Every tuner is in use."
        press(up)
        shown("Every tuner is in use.")
        focused("Try again")
        picture("live-refused")
        press(down)
        focused("Next channel: 103 Night Films")
        press(select)
        on("c", 4)
        // The arrows are the channels again.
        press(up)
        on("d", 5)
    }

    @Test @Config(qualifiers = "w960dp-h540dp-land-mdpi") fun theRemotePlaysAndStarsAStation() {
        assumeTrue(isTv)
        start()
        press(right)
        focused("Radio")
        press(select)
        focused("Harbour FM")
        press(select)
        tuned("h")
        focused("Harbour FM")
        picture("live-radio")
        fun star(name: String) = until("the remote isn't on $name's star") { ui.onAllNodes(isFocused() and hasContentDescription("Favourite $name")).fetchSemanticsNodes().isNotEmpty() }
        press(right)
        star("Harbour FM")
        press(select)
        shown("Favourites")
        star("Harbour FM")
        press(down)
        star("Night Radio")
        press(left)
        focused("Night Radio")
    }
}
