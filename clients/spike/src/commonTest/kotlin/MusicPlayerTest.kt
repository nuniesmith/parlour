import kotlinx.coroutines.test.*
import kotlinx.serialization.json.*
import parlour.api.Song
import kotlin.random.Random
import kotlin.test.*

@OptIn(kotlinx.coroutines.ExperimentalCoroutinesApi::class)
class MusicPlayerTest {
    private class Rig(val test: TestScope, val plan: String = "DirectPlay") {
        val calls = mutableListOf<String>()
        var asked = 0
        var notReady = 0
        var stop = false
        val output = BookPlayerTest.Output { test.currentTime }
        fun json(id: String, planned: Boolean = true) = """{"id":"$id","album_id":"al","album":"Tides","title":"Song $id","artists":[{"id":"x","name":"Ann"},{"id":"y","name":"Bo"}],
            "has_cover":false,"is_favorite":false,"file_id":"f$id","duration_ms":60000,"stream_url":"/api/v1/$id?n=$asked"${if (planned) ""","plan":{"action":"$plan"}""" else ""}}"""
        fun song(id: String, planned: Boolean = true): Song = Json { ignoreUnknownKeys = true }.decodeFromString(json(id, planned))
        val api = Phone { method, path, body, _ ->
            if (path == "profiles") return@Phone "[]"
            if (path.startsWith("music/tracks?ids=")) { asked++; return@Phone "[${json(path.substringAfter("ids=").substringBefore("&"))}]" }
            if (method == "HEAD") { if (notReady-- > 0) throw NotReady(); return@Phone "" }
            val sent = Json.parseToJsonElement(body!!).jsonObject
            calls.add("${path.substringAfterLast('/')} ${sent.getValue("item_id").jsonPrimitive.content} ${sent.getValue("position_ms").jsonPrimitive.content}")
            if (stop && path.endsWith("progress")) throw StoppedByAdmin()
            """{"session_id":"s"}"""
        }
        suspend fun open(): MusicPlayer {
            api.restore("""{"token":"fixture"}""")
            return MusicPlayer(api, "https://h", output, test.backgroundScope, Random(1), clock = { test.currentTime })
        }
        fun after(ms: Long) { test.advanceTimeBy(ms); test.runCurrent() }
    }

    private fun queue(ids: String, index: Int, rig: Rig) = SongQueue(ids.mapIndexed { i, id -> Queued(i, rig.song(id.toString()), 0) }, index)
    private val SongQueue.ids get() = songs.joinToString("") { it.song.id }

    @Test fun shufflingMovesOnlyWhatIsToComeAndCanBeUndone() = runTest {
        val mixed = queue("abcdefgh", 2, Rig(this)).shuffled(true, Random(1))
        assertEquals("abc", mixed.ids.take(3))
        assertNotEquals("abcdefgh", mixed.ids)
        assertEquals("abcdefgh", mixed.ids.toList().sorted().joinToString(""))
        val back = mixed.copy(index = 5).shuffled(false, Random(1))
        assertEquals("abcdefgh", back.ids)
        assertEquals(mixed.songs[5].key, back.current?.key)
    }

    @Test fun theQueueKeepsItsPlaceWhenItChanges() = runTest {
        val rig = Rig(this)
        val queue = queue("aba", 2, rig)
        assertEquals("ba" to 1, queue.minus(0).let { it.ids to it.index })
        assertSame(queue, queue.minus(2))
        assertEquals("abxa", queue("aba", 1, rig).plus(listOf(Queued(9, rig.song("x"), 0)), next = true).ids)
        assertEquals(listOf(null, 0, 2, 0), listOf(queue.after(Repeat.Off, true), queue.after(Repeat.All, true), queue.after(Repeat.One, true), queue.after(Repeat.One, false)))
    }

    @Test fun oneSongFollowsAnotherAndEachIsReportedOnce() = runTest {
        val rig = Rig(this); val player = rig.open()
        player.play(listOf(rig.song("a"), rig.song("b")))
        rig.after(20_000)
        assertEquals("Song a", player.song?.title)
        rig.output.events!!.ended()
        rig.after(1000)
        assertEquals(listOf("start a 0", "progress a 15000", "stopped a 60000", "start b 0"), rig.calls)
        assertEquals(listOf("https://h/api/v1/a?n=0 @0", "https://h/api/v1/b?n=0 @0"), rig.output.loads)
        rig.output.events!!.ended()
        rig.after(1000)
        assertFalse(player.on)
        assertEquals("stopped b 60000", rig.calls.last())
        player.toggle(); rig.after(1000)
        assertEquals("start b 0", rig.calls.last(), "the last song again, from its start")
    }

    @Test fun theNextSongIsLinedUpAndReportedWhenItBegins() = runTest {
        val rig = Rig(this); val player = rig.open(); val out = rig.output; out.gapless = true
        player.play(listOf(rig.song("a"), rig.song("b"), rig.song("c")))
        rig.after(20_000)
        assertEquals("https://h/api/v1/b?n=0", out.next)
        out.length = 5; out.goOn(); rig.after(1000)
        assertEquals("b", player.song?.id)
        assertEquals(listOf("start a 0", "progress a 15000", "stopped a 60000", "start b 0"), rig.calls, "a's own length, not b's")
        assertTrue(player.playing && player.position in 500..1000)
        assertEquals("https://h/api/v1/c?n=0", out.next)
        out.goOn(); rig.after(1000)
        assertNull(out.next, "nothing after the last one")
        out.events!!.ended(); rig.after(100)
        assertFalse(player.on)
    }

    @Test fun songsSoundEquallyLoudAndAnAlbumKeepsItsBalance() = runTest {
        val rig = Rig(this); val player = rig.open(); val out = rig.output; out.gapless = true
        // -20 dB is a tenth of the volume, -6 dB half of it.
        val a = rig.song("a").copy(albumId = "one", gainDb = -20.0, albumGainDb = -6.0)
        val b = rig.song("b").copy(albumId = "one", gainDb = 0.0, albumGainDb = -6.0)
        val c = rig.song("c").copy(albumId = "two", gainDb = -20.0, albumGainDb = -40.0)
        val new = rig.song("d").copy(albumId = "three")
        fun heard(share: Double) = assertEquals(share, out.volume, 0.002)
        player.play(listOf(a, b, c, new)); rig.after(100)
        heard(0.501)
        out.goOn(); rig.after(100); heard(0.501)
        out.goOn(); rig.after(100); heard(0.1)
        player.evenOut(false); heard(1.0)
        out.goOn(); rig.after(100); heard(1.0)
        player.evenOut(true); heard(1.0)
        player.play(listOf(a, b), 0, shuffle = true); rig.after(100); heard(0.1)
    }

    @Test fun lyricsGoAlongWithTheQueue() = runTest {
        val api = Phone { _, path, _, _ -> when (path) {
            "profiles" -> "[]"
            "music/tracks/a/lyrics" -> """{"passages":[{"start_ms":0,"text":""},{"start_ms":2000,"text":"Low"},{"start_ms":4000,"text":"water"}]}"""
            "music/tracks/b/lyrics" -> """{"passages":[{"start_ms":null,"text":"Bell"}]}"""
            else -> error(path)
        } }
        api.restore("""{"token":"fixture"}""")
        val rig = Rig(this); val player = rig.open(); val page = LyricsPage()
        player.play(listOf(rig.song("a"), rig.song("b"))); page.load(api, "a")
        rig.after(3100)
        assertTrue(page.timed)
        assertEquals("Low", page.lines!![page.now(player)].text)
        page.follow = false
        player.next(); rig.after(3100)
        assertEquals(-1, page.now(player), "the words are still the last song's")
        page.load(api, "b")
        assertFalse(page.timed)
        assertEquals(-1, page.now(player))
        assertTrue(page.follow, "a new song is followed again")
    }

    @Test fun whatFollowsChangesWithTheQueue() = runTest {
        val rig = Rig(this); val player = rig.open(); val out = rig.output; out.gapless = true
        fun next() = rig.after(100).let { out.next?.substringAfter("v1/")?.substringBefore("?") }
        player.play(listOf(rig.song("a"), rig.song("b")))
        assertEquals("b", next())
        player.add(listOf(rig.song("x")), next = true); assertEquals("x", next())
        player.remove(player.queue.songs[1].key); assertEquals("b", next())
        player.remove(player.queue.songs[1].key); assertNull(next())
        player.repeatNext(); assertEquals("a", next(), "all: from the top")
        player.repeatNext(); assertEquals("a", next(), "one")
        out.goOn(); assertEquals("a", next(), "again and again")
        player.repeatNext(); assertNull(next())
        assertEquals(1, out.loads.count { it.endsWith("@0") }, "the song playing was never loaded again")
    }

    @Test fun aCopyIsLinedUpOnlyOnceItIsMade() = runTest {
        val rig = Rig(this, plan = "Transcode"); val player = rig.open(); val out = rig.output; out.gapless = true
        player.play(listOf(rig.song("a"), rig.song("b")))
        rig.notReady = 1; rig.after(0)
        rig.after(1500); assertNull(out.next)
        rig.after(10_000); assertNotNull(out.next)
    }

    @Test fun aBrokenNextSongDoesNotStopTheOneBefore() = runTest {
        val rig = Rig(this); val player = rig.open(); val out = rig.output; out.gapless = true
        player.play(listOf(rig.song("a"), rig.song("b")))
        rig.after(30_000)
        out.events!!.failed(); rig.after(1000)
        assertEquals("a", player.song?.id)
        assertTrue(player.playing)
        assertNull(out.next, "one by one after a failure")
        out.events!!.ended(); rig.after(1000)
        assertEquals("b", player.song?.id)
    }

    @Test fun aCopyIsWaitedForUnlessTheListenerPauses() = runTest {
        val rig = Rig(this, plan = "Transcode"); val player = rig.open()
        rig.notReady = 2
        player.play(listOf(rig.song("a")))
        rig.after(1000)
        assertTrue(player.preparing && player.on && rig.output.loads.isEmpty())
        rig.after(4000)
        assertTrue(player.playing && !player.preparing)
        rig.notReady = 1
        player.play(listOf(rig.song("b"))); rig.after(500)
        player.pause(); rig.after(5000)
        assertFalse(player.playing, "paused while it was being made")
        player.toggle(); rig.after(500)
        assertTrue(player.playing)
    }

    @Test fun aSongFromSearchOrWithAnOldAddressIsAskedForAgain() = runTest {
        val rig = Rig(this); val player = rig.open()
        player.play(listOf(rig.song("a", planned = false)))
        rig.after(10_000)
        assertEquals(listOf("https://h/api/v1/a?n=1 @0"), rig.output.loads)
        rig.output.events!!.failed()
        rig.after(1000)
        assertEquals("https://h/api/v1/a?n=2 @10000", rig.output.loads.last())
        rig.output.events!!.failed()
        rig.after(1000)
        assertEquals(2, rig.output.loads.size, "once only")
        assertNotNull(player.error)
    }

    @Test fun anAdminStopHoldsUntilPlayIsPressed() = runTest {
        val rig = Rig(this); val player = rig.open()
        player.play(listOf(rig.song("a"), rig.song("b")))
        rig.stop = true
        rig.after(16_000)
        assertFalse(player.on)
        assertEquals("An administrator stopped the music.", player.error)
        val before = rig.calls.size
        rig.after(60_000)
        assertEquals(before, rig.calls.size)
    }

    @Test fun previousGoesBackOnlyAtTheStartOfASong() = runTest {
        val rig = Rig(this); val player = rig.open()
        player.play(listOf(rig.song("a"), rig.song("b")), 1)
        rig.after(5000)
        player.previous(); rig.after(1000)
        assertEquals("b", player.song?.id)
        player.previous(); rig.after(100)
        assertEquals("a", player.song?.id)
    }
}
