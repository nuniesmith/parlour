import kotlinx.coroutines.test.*
import kotlinx.serialization.json.*
import parlour.api.Book
import kotlin.test.*

@OptIn(kotlinx.coroutines.ExperimentalCoroutinesApi::class)
class BookPlayerTest {
    /** Plays in the test's time, one file at a time. */
    internal class Output(val time: () -> Long) : Speaker {
        var events: SpeakerEvents? = null
        val loads = mutableListOf<String>()
        var from = 0L; var since: Long? = null; var speed = 1.0; var closed = false; var shown = ""
        var length = 0L
        override fun listen(events: SpeakerEvents?, back: Int) { this.events = events }
        override fun length() = length
        override fun load(url: String, position: Long, play: Boolean, speed: Double) {
            loads.add("$url @$position"); next = null; since = null; from = position; this.speed = speed
            if (play) play(speed)
        }
        /** What follows by itself, when [gapless]. */
        var gapless = false; var next: String? = null
        override fun next(url: String?): Boolean { if (gapless) next = url; return gapless }
        fun goOn() { loads.add("${checkNotNull(next)} by itself"); next = null; from = 0; since = time(); events?.moved() }
        var volume = 1.0
        override fun volume(share: Double) { volume = share }
        override fun play(speed: Double) { from = place(); this.speed = speed; since = time(); events?.playing(true) }
        override fun pause() { from = place(); since = null; events?.playing(false) }
        // Like the phone's: a seek goes on playing unless it was paused.
        override fun seek(position: Long) { from = position; if (since != null) { since = time(); events?.playing(true) } }
        override fun place() = from + (since?.let { ((time() - it) * speed).toLong() } ?: 0)
        override fun show(title: String, book: Book, elapsed: Long, length: Long, speed: Double, playing: Boolean) { shown = "$title $elapsed/$length" }
        override fun cover(data: String?) {}
        override fun live(url: String) = error("not a station")
        override fun station(name: String, title: String?, playing: Boolean) = error("not a station")
        override fun song(title: String, artist: String, album: String, elapsed: Long, length: Long, playing: Boolean) { shown = "$title $elapsed/$length" }
        override fun close() { closed = true }
    }

    private class Rig(val test: TestScope, val resume: Long = 0, val finished: Boolean = false, val copy: Boolean = false, val speed: Double = 1.0) {
        val calls = mutableListOf<String>()
        var notReady = 0
        var fetched = 0
        var stop = false
        var offline = false
        val output = Output { test.currentTime }
        // Two files of 60 s; chapters at 0, 40 and 80 s.
        private val json get() = """{"id":"b","title":"Tides","authors":["Ann"],"duration_ms":120000,
            "progress":{"position_ms":$resume,"finished":$finished},
            "tracks":[{"start_ms":0,"stream_url":"/api/v1/one?n=$fetched"},
              {"start_ms":60000,"stream_url":"/api/v1/two?n=$fetched","plan":{"action":"${if (copy) "Transcode" else "DirectPlay"}"}}],
            "chapters":[{"title":"A","start_ms":0,"end_ms":40000},{"title":"B","start_ms":40000,"end_ms":80000},{"title":"C","start_ms":80000,"end_ms":120000}]}"""
        val api = Phone { method, path, body, _ ->
            if (path == "profiles") return@Phone "[]"
            if (offline) error("offline")
            if (path.startsWith("audiobooks/b?")) { fetched++; return@Phone json }
            if (method == "HEAD") { if (notReady-- > 0) throw NotReady(); return@Phone "" }
            val sent = Json.parseToJsonElement(body!!).jsonObject.filterKeys { it !in listOf("item_id", "duration_ms", "client_name") }
            calls.add("${path.substringAfterLast('/')} " + sent.values.joinToString(" ") { it.jsonPrimitive.content })
            if (stop && path.endsWith("playback/progress")) throw StoppedByAdmin()
            if (method == "PUT") """{"position_ms":${sent["position_ms"]},"finished":${sent["finished"] ?: false}}""" else """{"session_id":"s"}"""
        }
        lateinit var player: BookPlayer
        suspend fun open(): BookPlayer {
            api.restore("""{"token":"fixture"}""")
            player = BookPlayer(api, api.book("b"), "https://h", output, test.backgroundScope, speed, clock = { test.currentTime })
            return player
        }
        fun after(ms: Long) { test.advanceTimeBy(ms); test.runCurrent() }
    }

    @Test fun openingABookPlaysAndSavesNothing() = runTest {
        val rig = Rig(this, resume = 70_000)
        val player = rig.open()
        rig.after(60_000)
        assertEquals(70_000, player.position)
        assertEquals(emptyList(), rig.calls + rig.output.loads)
        assertEquals(0, Rig(this, resume = 70_000, finished = true).open().position)
    }

    @Test fun resumesInTheRightFileAndSavesOnlyPlayedTime() = runTest {
        val rig = Rig(this, resume = 70_000, speed = 2.0)
        val player = rig.open()
        player.play(); rig.after(1)
        assertEquals(listOf("https://h/api/v1/two?n=1 @10000"), rig.output.loads)
        rig.after(4999); player.pause(); rig.after(100_000)
        // 5 s of listening at double speed moved 10 s; the pause counts nothing.
        assertTrue(player.position in 79_000..80_000, "${player.position}")
        assertEquals("start 70000", rig.calls.first())
        val saved = rig.calls.drop(1)
        assertEquals(2, saved.size, "$saved")
        assertTrue(saved[1].startsWith("progress ") && saved[1].split(" ").last().toLong() in 4990..5000, "$saved")
    }

    @Test fun savesEveryFifteenSeconds() = runTest {
        val rig = Rig(this)
        rig.open().play(); rig.after(31_000)
        val reports = rig.calls.filter { it.endsWith(" 15000") && " s " in it }
        assertEquals(2, reports.size, "${rig.calls}")
    }

    @Test fun goesOnToTheNextFileAndFinishesTheBook() = runTest {
        val rig = Rig(this, resume = 50_000)
        val player = rig.open()
        player.play(); rig.after(10_000)
        rig.output.pause(); rig.output.events!!.ended(); rig.after(500)
        assertEquals("https://h/api/v1/two?n=1 @0", rig.output.loads.last())
        assertTrue(player.playing)
        rig.after(59_500)
        rig.output.events!!.ended(); rig.after(1)
        assertFalse(player.playing)
        assertNull(rig.output.since, "the end of a phone call would start it again")
        assertEquals(120_000, player.position)
        assertTrue("progress 120000 true" in rig.calls, "${rig.calls}")
        assertTrue(rig.calls.last().startsWith("stopped 120000 s"), "${rig.calls}")
        player.skip(-10); rig.after(1)
        assertFalse(player.playing, "moving in a finished book doesn't start it")
        player.skip(10); rig.after(1)
        player.play(); rig.after(1)
        assertEquals("https://h/api/v1/one?n=1 @0", rig.output.loads.last(), "a finished book starts over")
    }

    @Test fun waitsForACopyAndStartsWhereTheListenerMovedMeanwhile() = runTest {
        val rig = Rig(this, resume = 70_000, copy = true)
        rig.notReady = 2
        val player = rig.open()
        player.play(); rig.after(1000)
        assertTrue(player.preparing)
        player.skip(30); rig.after(1000)
        assertTrue(rig.output.loads.isEmpty())
        rig.after(3000)
        assertEquals(listOf("https://h/api/v1/two?n=1 @40000"), rig.output.loads)
        assertTrue(player.playing && !player.preparing)
    }

    @Test fun skippingAcrossFilesKeepsPausedPaused() = runTest {
        val rig = Rig(this, resume = 50_000)
        val player = rig.open()
        player.skip(30); rig.after(1)
        assertFalse(player.playing)
        assertEquals("C 0/40000", rig.output.shown)
        player.skip(-500); assertEquals(0, player.position)
        player.skip(500); assertEquals(120_000, player.position)
    }

    @Test fun sleepsByTimeAndAtTheEndOfAChapter() = runTest {
        val rig = Rig(this)
        val player = rig.open()
        player.play(); player.sleepIn(1); player.pause(); rig.after(90_000)
        assertEquals(60_000, player.sleepLeft, "paused time doesn't count")
        player.sleepAtEndOfChapter(); assertNull(player.sleepLeft)
        player.play(); rig.after(41_000)
        assertFalse(player.playing)
        assertTrue(player.position in 40_000..40_600, "${player.position}")
        player.sleepIn(1); player.seek(0); player.play(); rig.after(61_000)
        assertFalse(player.playing)
        assertNull(player.sleepLeft)
    }

    @Test fun anExpiredAddressIsAskedForAgainOnce() = runTest {
        val rig = Rig(this, resume = 10_000)
        val player = rig.open()
        player.play(); rig.after(2000)
        rig.output.events!!.failed(); rig.after(1)
        assertTrue(rig.output.loads.last().startsWith("https://h/api/v1/one?n=2 @1"), "${rig.output.loads}")
        assertTrue(player.playing)
        rig.offline = true
        rig.output.events!!.failed(); rig.after(1)
        assertFalse(player.playing)
        assertNotNull(player.error)
        rig.offline = false
        player.play(); rig.after(1)
        assertTrue(player.playing, "Play tries again")
    }

    @Test fun anAdminStopPausesAndSaysSo() = runTest {
        val rig = Rig(this)
        val player = rig.open()
        player.play(); rig.after(1000)
        rig.stop = true; rig.after(15_000)
        assertFalse(player.playing)
        assertEquals("An administrator stopped this listening session.", player.error)
        val calls = rig.calls.size
        rig.after(60_000); assertEquals(calls, rig.calls.size, "nothing more is reported")
        rig.stop = false
        player.play(); rig.after(1)
        assertTrue(rig.output.loads.last().startsWith("https://h/api/v1/one?n=2"), "with new addresses")
        assertTrue(rig.calls.last().startsWith("start "))
    }

    @Test fun aClosedPlayerLeavesThePlaceItReached() = runTest {
        val rig = Rig(this, resume = 10_000)
        val player = rig.open()
        assertEquals(10_000, player.left.positionMs)
        player.play(); rig.after(20_000)
        // The last save was at 25 s.
        assertEquals(30_000, player.left.positionMs)
        player.close()
        assertEquals(30_000, player.book.copy(progress = player.left).resumePosition)
    }

    @Test fun closingAPausedPlayerMovesNothing() = runTest {
        val rig = Rig(this)
        val player = rig.open()
        player.play(); rig.after(20_000); player.pause(); rig.after(1)
        assertTrue("progress 20000" in rig.calls, "${rig.calls}")
        // Hours later, another device is further on.
        rig.calls.clear(); rig.after(5 * 3_600_000L)
        player.close(); rig.after(1)
        assertEquals(listOf("stopped 20000 s 0"), rig.calls)
    }

    @Test fun aPlaceTheServerDidNotTakeIsSentAgain() = runTest {
        val rig = Rig(this)
        val player = rig.open()
        player.play(); rig.after(20_000)
        rig.offline = true; player.pause(); rig.after(1)
        assertNotNull(player.error)
        rig.offline = false; player.close(); rig.after(1)
        assertTrue("progress 20000" in rig.calls, "${rig.calls}")
    }

    @Test fun closingEndsTheSession() = runTest {
        val rig = Rig(this)
        val player = rig.open()
        player.play(); rig.after(3000)
        player.close(); rig.after(1)
        assertTrue(rig.output.closed)
        assertTrue(rig.calls.last().startsWith("stopped "), "${rig.calls}")
        assertTrue(rig.calls.last().endsWith(" 3000") || rig.calls.last().endsWith(" 3001"), "${rig.calls}")
    }
}
