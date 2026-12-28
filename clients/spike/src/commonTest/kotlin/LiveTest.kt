import kotlinx.coroutines.test.*
import kotlinx.serialization.json.*
import parlour.api.*
import kotlin.test.*

@OptIn(kotlinx.coroutines.ExperimentalCoroutinesApi::class)
class LiveTest {
    /** Three channels in a ring, and a server that remembers what it was told. */
    private class Rig(val test: TestScope) : LiveScreen {
        val calls = mutableListOf<String>()
        val opened = mutableListOf<String>()
        var shuts = 0
        var admin = false
        var refusal: String? = null
        var away = false
        var wait = 0L
        var sessions = 0
        lateinit var state: LiveState
        val api = Phone { _, path, body, _ ->
            when {
                path == "profiles" -> "[]"
                path.substringBefore("&convert=true").endsWith("playback-info?client=ios") -> {
                    val id = path.split('/')[2]
                    calls.add("tune $id" + if ("convert" in path) " converted" else "")
                    if (wait > 0) kotlinx.coroutines.delay(wait)
                    if (away) throw Unreachable()
                    refusal?.let { throw TransportError(it) }
                    """{"channel_id":"$id","stream_url":"/api/v1/$id.m3u8"}"""
                }
                path.startsWith("livetv/channels/") -> {
                    kotlinx.coroutines.delay(100)
                    if (away) throw Unreachable()
                    val id = path.substringAfterLast('/').toInt()
                    fun near(n: Int) = """{"id":"$n","number":"10$n","name":"N$n"}"""
                    """{"id":"$id","number":"10$id","name":"N$id","up":${near((id + 1) % 3)},"down":${near((id + 2) % 3)}}"""
                }
                else -> {
                    val sent = Json.parseToJsonElement(body!!).jsonObject
                    calls.add(path.substringAfter('/') + " " + sent.getValue("channel_id").jsonPrimitive.content + (sent["session_id"]?.let { " " + it.jsonPrimitive.content } ?: ""))
                    if (admin && path == "playback/progress") throw StoppedByAdmin()
                    if (path == "playback/start") """{"session_id":"s${++sessions}"}""" else ""
                }
            }
        }
        override fun show(state: LiveState) { this.state = state }
        override fun open(url: String) { opened.add(url) }
        override fun shut() { shuts++ }
        fun after(ms: Long) { test.advanceTimeBy(ms); test.runCurrent() }
        fun took() = calls.toList().also { calls.clear() }
        suspend fun tv() = LiveTv(api.also { it.restore("""{"token":"fixture"}""") }, "https://h", Channel("0", "N0"), test.backgroundScope).also { it.start(this) }
        fun tuner(scope: kotlinx.coroutines.CoroutineScope = test.backgroundScope) = Tuner(api, "https://h", this, scope, { test.currentTime })
    }

    @Test fun aSessionStartsWithThePictureAndEndsOnClose() = runTest {
        val rig = Rig(this)
        val tv = rig.tv()
        rig.after(200)
        assertEquals(listOf("https://h/api/v1/0.m3u8"), rig.opened)
        assertEquals("100 N0" to false, rig.state.label to rig.state.tuning)
        assertEquals(listOf("tune 0"), rig.took(), "nothing is reported before it plays")
        tv.playing(); tv.playing()
        rig.after(20_001)
        assertEquals(listOf("start 0", "progress 0 s1", "progress 0 s1"), rig.took())
        tv.close()
        rig.after(30_000)
        assertEquals(listOf("stopped 0 s1"), rig.took())
        assertEquals(1, rig.shuts)
    }

    @Test fun aChannelThisDeviceCannotDecodeIsAskedForConvertedOnce() = runTest {
        val rig = Rig(this)
        val tv = rig.tv()
        rig.after(200)
        assertTrue(tv.convert())
        assertTrue(tv.convert(), "already on its way")
        rig.after(200)
        assertEquals(listOf("tune 0", "tune 0 converted"), rig.took())
        assertFalse(tv.convert(), "it can't be made simpler")
        tv.playing(); rig.after(1)
        tv.lost(); rig.after(200)
        assertEquals("tune 0 converted", rig.took().last(), "also after the stream stops")
        tv.step(true); rig.after(300)
        assertEquals("tune 1", rig.took().last(), "another channel as it is")
    }

    @Test fun quickPressesPassOverChannels() = runTest {
        val rig = Rig(this)
        val tv = rig.tv()
        rig.after(200)
        tv.playing(); rig.after(1); rig.took()
        // Up to 1, and on to 2 before 1 has loaded.
        tv.step(true); tv.step(true)
        rig.after(300)
        assertEquals(listOf("stopped 0 s1", "tune 2"), rig.took())
        assertEquals("102 N2", rig.state.label)
        // Up from the last wraps to the first; down goes back.
        tv.step(true); rig.after(200)
        assertEquals("100 N0", rig.state.label)
        tv.step(false); rig.after(200)
        assertEquals("102 N2", rig.state.label)
    }

    @Test fun aLateAnswerDoesNotOpenTheChannelThatWasLeft() = runTest {
        val rig = Rig(this)
        rig.wait = 5_000
        val tv = rig.tv()
        rig.after(1_000)
        assertTrue(rig.state.tuning)
        tv.step(true)
        rig.after(20_000)
        assertEquals(listOf("https://h/api/v1/1.m3u8"), rig.opened)
        tv.close(); rig.after(1)
        assertEquals(listOf("tune 0", "tune 1"), rig.took(), "neither played, so neither was a session")
    }

    @Test fun aLostStreamIsAskedForAgainOnceAMinute() = runTest {
        val rig = Rig(this)
        rig.api.restore("""{"token":"fixture"}""")
        val tuner = rig.tuner()
        tuner.tune { "0" }; rig.after(1)
        tuner.playing(); rig.after(1); rig.took()
        tuner.lost(); tuner.lost(); rig.after(1)
        assertEquals(listOf("progress 0 s1", "tune 0", "stopped 0 s1").sorted(), rig.took().sorted())
        assertEquals(2, rig.opened.size)
        tuner.playing(); rig.after(30_000); rig.took()
        tuner.lost(); rig.after(1)
        assertEquals("It stopped playing.", tuner.problem)
        assertFalse(tuner.tuning)
        assertEquals(2, rig.opened.size)
        assertFalse(rig.took().any { it.startsWith("tune") })
        // Asking by hand starts afresh, and after a minute it may again.
        tuner.tune { "0" }; rig.after(1); tuner.playing()
        assertNull(tuner.problem)
        tuner.lost(); rig.after(1); tuner.playing(); rig.after(60_000)
        tuner.lost(); rig.after(1)
        assertNull(tuner.problem)
        assertEquals(5, rig.opened.size)
    }

    @Test fun aServerThatStartsAgainIsWaitedForAMinute() = runTest {
        val rig = Rig(this)
        rig.api.restore("""{"token":"fixture"}""")
        val tuner = rig.tuner()
        tuner.tune { "0" }; rig.after(1); tuner.playing(); rig.after(1)
        rig.away = true
        tuner.lost(); rig.after(15_000)
        assertTrue(tuner.tuning); assertNull(tuner.problem)
        rig.away = false; rig.after(2_000)
        assertFalse(tuner.tuning)
        assertEquals(2, rig.opened.size)
        // One that stays away isn't waited for, and doesn't start to play by itself later on.
        rig.after(60_000); tuner.playing(); rig.after(1)
        rig.away = true
        tuner.lost(); rig.after(59_000)
        assertTrue(tuner.tuning)
        rig.after(5_000)
        assertEquals("Could not reach Parlour. Check the address and connection.", tuner.problem)
        rig.away = false; rig.after(60_000)
        assertEquals(2, rig.opened.size)
        // Stopping ends the wait.
        rig.away = true; tuner.tune { "0" }; rig.after(1)
        tuner.stop(); rig.away = false; rig.after(60_000)
        assertEquals(2, rig.opened.size)
    }

    @Test fun aPressWhileTheServerIsAwayIsTakenOnceItIsBack() = runTest {
        val rig = Rig(this)
        val tv = rig.tv()
        rig.after(200)
        rig.away = true
        tv.step(true); rig.after(5_000); tv.step(true); rig.after(5_000)
        assertTrue(rig.state.tuning)
        rig.away = false; rig.after(3_000)
        assertEquals("102 N2" to false, rig.state.label to rig.state.tuning)
        assertEquals("https://h/api/v1/2.m3u8", rig.opened.last())
        assertEquals(2, rig.opened.size, "the one passed over isn't started")
    }

    @Test fun anAdministratorsStopIsNotRestarted() = runTest {
        for (byReport in listOf(true, false)) {
            val rig = Rig(this)
            rig.api.restore("""{"token":"fixture"}""")
            val tuner = rig.tuner()
            tuner.tune { "0" }; rig.after(1)
            tuner.playing(); rig.after(1); rig.took()
            rig.admin = true
            if (byReport) rig.after(10_000) else { tuner.lost(); rig.after(1) }
            assertEquals("An administrator stopped this.", tuner.problem)
            assertFalse(tuner.tuning)
            rig.after(60_000)
            assertEquals(listOf("progress 0 s1"), rig.took())
            assertEquals(1, rig.shuts)
        }
    }

    @Test fun aRefusalSaysWhyAndCanBeTriedAgain() = runTest {
        val rig = Rig(this)
        rig.refusal = "All tuners are in use."
        val tv = rig.tv()
        rig.after(200)
        assertEquals("All tuners are in use." to false, rig.state.problem to rig.state.tuning)
        rig.refusal = null
        tv.retry(); rig.after(200)
        assertNull(rig.state.problem)
        assertEquals(1, rig.opened.size)
    }

    private class Sound : Speaker {
        var events: SpeakerEvents? = null
        val heard = mutableListOf<String>()
        override fun song(title: String, artist: String, album: String, elapsed: Long, length: Long, playing: Boolean) = error("not a song")
        override fun listen(events: SpeakerEvents?, back: Int) { this.events = events }
        override fun live(url: String) { heard.add("live"); events?.playing(true) }
        override fun pause() { heard.add("pause"); events?.playing(false) }
        override fun station(name: String, title: String?, playing: Boolean) { heard.add("$title $playing") }
        override fun close() { heard.add("close") }
        override fun load(url: String, position: Long, play: Boolean, speed: Double) = error("not a book")
        override fun next(url: String?) = false
        override fun volume(share: Double) = error("not a song")
        override fun play(speed: Double) = error("not a book")
        override fun seek(position: Long) = error("not a book")
        override fun place() = 0L
        override fun length() = 0L
        override fun show(title: String, book: Book, elapsed: Long, length: Long, speed: Double, playing: Boolean) = error("not a book")
        override fun cover(data: String?) {}
    }

    @Test fun pausingAStationEndsItsSessionAndPlayingTunesInAgain() = runTest {
        val calls = mutableListOf<String>()
        val api = Phone { method, path, _, _ ->
            if (path != "profiles") calls.add("$method $path")
            when {
                path == "profiles" -> "[]"
                path.endsWith("now-playing") -> """{"title":" First Light ","since":null}"""
                path.startsWith("livetv") -> """{"channel_id":"r","stream_url":"/api/v1/r"}"""
                else -> """{"session_id":"s"}"""
            }
        }
        api.restore("""{"token":"fixture"}""")
        val sound = Sound()
        val radio = RadioPlayer(api, Station("r", "Harbour FM"), "https://h", sound, backgroundScope)
        fun after(ms: Long) { advanceTimeBy(ms); runCurrent() }
        radio.play(); after(1)
        assertTrue(radio.playing)
        assertEquals("First Light", radio.title)
        assertEquals("First Light true", sound.heard.last())
        // Another app's sound pauses it: the tuner is let go.
        sound.events!!.playing(false); after(30_000)
        assertFalse(radio.playing)
        assertEquals("POST playback/stopped", calls.last())
        sound.events!!.remotePlay(); after(1)
        assertTrue(radio.playing)
        assertEquals(2, calls.count { it.startsWith("GET livetv") })
        assertEquals(2, calls.count { it == "POST playback/start" })
        radio.close(); after(1)
        assertEquals("close", sound.heard.last())
        assertEquals(2, calls.count { it == "POST playback/stopped" })
    }

    private fun programme(from: String, to: String) = Programme("p", "Tides", "2026-12-23T$from:00Z", "2026-12-23T$to:00Z")
    private fun at(time: String) = millis("2026-12-23T$time:00Z")

    @Test fun programmesAreCutToTheTimeShown() {
        val span = at("10:00")..at("12:00")
        assertEquals(at("10:00")..at("10:45"), programme("09:30", "10:45").within(span))
        assertEquals(at("11:30")..at("12:00"), programme("11:30", "13:00").within(span))
        assertNull(programme("09:00", "10:00").within(span))
        assertNull(programme("12:00", "13:00").within(span))
        val on = programme("10:00", "11:00")
        assertTrue(on.airing(at("10:00")))
        assertFalse(on.airing(at("11:00")))
        assertEquals(0.25f, on.progress(at("10:15")))
        assertEquals(1f, on.progress(at("12:15")))
    }

    @Test fun theGuideOffersOnlyDaysItReaches() {
        // Clocks go forward on the second day here: it lasts 23 hours.
        val midnight = { day: Int -> at("00:00") + day * 24 * HOUR - if (day > 1) HOUR else 0 }
        assertEquals(1, guideDays(null, midnight).size)
        assertEquals(1, guideDays(midnight(1), midnight).size, "ending at midnight is not the next day")
        val days = guideDays(midnight(1) + 1, midnight)
        assertEquals(23 * HOUR, days.last().let { it.last - it.first })
        assertEquals(8, guideDays(midnight(30), midnight).size)
        assertEquals(days[1], shownSpan(days[1], at("10:40")))
        assertEquals(at("10:00")..midnight(1), shownSpan(days[0], at("10:40")))
        assertEquals(at("00:00"), shownSpan(days[0], at("00:10")).first)
        assertEquals(3 * HOUR, shownSpan(days[0], at("23:40")).let { it.last - it.first })
    }

    @Test fun theGuideAsksForTheTimeItShows() = runTest {
        var asked = ""
        val api = Phone { _, path, _, _ -> asked = path; if (path == "profiles") "[]" else """{"channels":[],"last_end":null}""" }
        api.restore("""{"token":"fixture"}""")
        api.guide("l", at("10:00")..at("12:30"))
        assertEquals("livetv/guide?library=l&from=2026-12-23T10%3A00%3A00Z&to=2026-12-23T12%3A30%3A00Z", asked)
    }
}
