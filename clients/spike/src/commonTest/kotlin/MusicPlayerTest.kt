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
