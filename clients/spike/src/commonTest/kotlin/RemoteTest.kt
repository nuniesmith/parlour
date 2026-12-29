import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.*
import kotlinx.serialization.json.*
import parlour.api.*
import kotlin.test.*

@OptIn(kotlinx.coroutines.ExperimentalCoroutinesApi::class)
class RemoteTest {
    /** A TV that takes 300 ms to do something. */
    private class Rig(val test: TestScope, playing: TvPlaying? = film(60_000)) {
        val orders = mutableListOf<String>()
        var tv: Tv? = Tv("t", "Living room", playing)
        var silent = false
        /** How long the server takes to say what plays. */
        var takes = 100L
        val remote = Remote(Phone { _, path, body, _ ->
            if (path == "profiles") return@Phone "[]"
            if (path == "televisions") {
                val then = listOfNotNull(tv)
                delay(takes)
                return@Phone Json.encodeToString(then)
            }
            assertEquals("televisions/t/orders", path)
            orders.add(body!!)
            delay(300)
            if (silent) throw Gone()
            val order = Json.decodeFromString<TvOrder>(body)
            val now = tv!!.playing
            tv = tv!!.copy(playing = when (order.action) {
                "pause" -> now!!.copy(paused = true)
                "resume" -> now!!.copy(paused = false)
                "seek" -> now!!.copy(positionMs = order.positionMs!!)
                "stop" -> null
                else -> film(5_000).copy(title = "Another")
            })
            Json.encodeToString(tv)
        }.also { test.launch { it.restore("""{"token":"fixture"}""") }; test.runCurrent() }, test.backgroundScope) { test.currentTime }

        init { remote.take(tv!!) }
        val playing get() = remote.tv?.playing
        fun after(ms: Long) { test.advanceTimeBy(ms); test.runCurrent() }
        fun look(ms: Long = 101) { test.backgroundScope.launch { remote.look() }; test.runCurrent(); after(ms) }
    }

    @Test fun aButtonShowsAtOnceAndNoOlderAnswerUndoesIt() = runTest {
        val rig = Rig(this)
        rig.look(0) // Asked before the button was pressed, answered after.
        rig.remote.toggle()
        assertEquals(true, rig.playing?.paused)
        rig.after(101)
        assertEquals(true, rig.playing?.paused, "what it was asked before")
        rig.look()
        assertEquals(true, rig.playing?.paused, "the TV hasn't done it yet")
        rig.after(200)
        assertEquals(listOf("""{"action":"pause"}"""), rig.orders)
        rig.remote.toggle()
        assertEquals(false, rig.playing?.paused)
        rig.after(301)
        rig.takes = 500
        rig.look(0)
        rig.remote.toggle()
        rig.after(501)
        assertEquals(true, rig.playing?.paused, "asked before the button, answered after the TV")
    }

    @Test fun quickPressesAddUpAndGoOneAfterTheOther() = runTest {
        val rig = Rig(this)
        rig.remote.skip(30); rig.remote.skip(30); rig.remote.skip(-10)
        assertEquals(110_000, rig.remote.place())
        rig.after(1)
        assertEquals(1, rig.orders.size, "the first is still on its way")
        // The TV's answer to the first doesn't take the bar back.
        rig.after(350)
        assertTrue(rig.remote.place() >= 110_000, "${rig.remote.place()}")
        rig.after(600)
        assertEquals(listOf(90_000, 120_000, 110_000).map { """{"action":"seek","position_ms":$it}""" }, rig.orders)
        // Never before the start, nor past the end.
        rig.remote.seek(3_000); rig.remote.skip(-10)
        rig.after(700)
        rig.remote.seek(6_000_000)
        rig.after(400)
        assertEquals(listOf(3_000, 0, 5_400_000).map { """{"action":"seek","position_ms":$it}""" }, rig.orders.drop(3))
    }

    @Test fun aTvThatDoesntAnswerIsNamedAndShownAsItIs() = runTest {
        val rig = Rig(this)
        rig.silent = true
        rig.remote.toggle()
        rig.after(301)
        assertEquals("Living room isn’t answering. Check that Parlour is open on it.", rig.remote.problem)
        rig.look()
        assertEquals(false, rig.playing?.paused)
        assertNotNull(rig.remote.problem, "gone before anyone could read it")
        rig.after(5_000); rig.look()
        assertNull(rig.remote.problem)
    }

    @Test fun aTvThatWentOffIsLetGo() = runTest {
        val rig = Rig(this)
        rig.tv = null
        rig.look()
        assertNull(rig.remote.tv)
        assertEquals("Living room is no longer on.", rig.remote.problem)
        rig.after(6_000); rig.look()
        assertNotNull(rig.remote.problem, "it stays until it is closed")
        rig.remote.watch(Video("f", "A film", "movie"))
        rig.after(400)
        assertEquals(emptyList(), rig.orders)
        rig.remote.leave()
        assertNull(rig.remote.problem)
    }

    @Test fun anAnswerAfterLettingGoDoesntTakeItBack() = runTest {
        val rig = Rig(this)
        rig.remote.toggle(); rig.after(100)
        rig.remote.leave()
        rig.after(400)
        assertNull(rig.remote.tv)
        assertEquals(1, rig.orders.size, "pressed before")
    }

    @Test fun thePlaceRunsOnWhileItPlaysAndNeverPastTheEnd() = runTest {
        val rig = Rig(this)
        rig.after(2_000)
        assertEquals(62_000, rig.remote.place())
        for (still in listOf(film(60_000).copy(paused = true), film(60_000).copy(loading = true))) {
            rig.tv = Tv("t", "Living room", still)
            rig.look(); rig.after(2_000)
            assertEquals(60_000, rig.remote.place())
        }
        rig.tv = Tv("t", "Living room", film(5_399_000))
        rig.look(); rig.after(2_000)
        assertEquals(5_400_000, rig.remote.place())
    }

    @Test fun whatIsPlayedGoesThereWithItsPlaylistAndEdition() = runTest {
        val rig = Rig(this, null)
        rig.remote.watch(Video("e", "The Low Tide", kind = "episode", seriesTitle = "Harbour", seasonNumber = 1, episodeNumber = 3, posterItemId = "s"), "l", "x")
        assertEquals(TvPlaying("Harbour", 0, paused = false, loading = true, next = false, line = "S1:E3 · The Low Tide", artwork = "items/s/artwork/poster?v=w300"), rig.playing)
        rig.after(301)
        assertEquals("Another", rig.playing?.title, "what it says itself")
        rig.remote.tune(Channel("c", "Harbour News", number = "101", logoUrl = "/api/v1/livetv/channels/c/logo"))
        assertEquals("101 Harbour News" to "livetv/channels/c/logo", rig.playing?.run { title to artwork })
        rig.after(301)
        assertEquals(listOf("""{"action":"watch","item_id":"e","file_id":"x","playlist_id":"l"}""", """{"action":"tune","channel_id":"c"}"""), rig.orders)
    }

    @Test fun onlyAnotherTitleOrTheEndCountsAsAChange() = runTest {
        val rig = Rig(this)
        val before = rig.remote.changes
        rig.remote.toggle(); rig.remote.skip(30); rig.after(700); rig.look()
        assertEquals(before, rig.remote.changes)
        rig.remote.stop(); rig.after(301); rig.look()
        assertEquals(before + 1, rig.remote.changes)
        assertNull(rig.playing)
        rig.remote.toggle(); rig.remote.skip(30); rig.remote.next()
        rig.after(700)
        assertEquals(3, rig.orders.size, "nothing plays, so there is nothing to pause or move")
    }
}

private fun film(position: Long) = TvPlaying("The Long Quay", position, paused = false, loading = false, next = false, durationMs = 5_400_000)
