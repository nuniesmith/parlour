import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.*
import kotlinx.serialization.json.*
import parlour.api.*
import kotlin.test.*

@OptIn(ExperimentalCoroutinesApi::class)
class PodcastsTest {
    private class Output(val time: () -> Long) : Speaker {
        var events: SpeakerEvents? = null; var length = 0L; var from = 0L; var since: Long? = null
        val loads = mutableListOf<String>(); var shown = ""; var covers = 0; var back = 0
        override fun song(title: String, artist: String, album: String, elapsed: Long, length: Long, playing: Boolean) = error("not a song")
        override fun listen(events: SpeakerEvents?, back: Int) { this.events = events; this.back = back }
        override fun load(url: String, position: Long, play: Boolean, speed: Double) { loads.add("$url @$position"); from = position; since = null; if (play) play(speed) }
        override fun next(url: String?) = false
        override fun volume(share: Double) = error("not a song")
        override fun play(speed: Double) { from = place(); since = time(); events?.playing(true) }
        override fun pause() { from = place(); since = null; events?.playing(false) }
        override fun seek(position: Long) { from = position; if (since != null) since = time() }
        override fun place() = from + (since?.let { time() - it } ?: 0)
        override fun length() = length
        override fun show(title: String, book: Book, elapsed: Long, length: Long, speed: Double, playing: Boolean) { shown = "$title $elapsed/$length" }
        override fun cover(data: String?) { covers++ }
        override fun live(url: String) = error("not a station")
        override fun station(name: String, title: String?, playing: Boolean) = error("not a station")
        override fun close() {}
    }

    private fun episode(delivery: String = "enclosure", length: String = "60000", position: Long = 0, asked: Int = 0) = """{"id":"e","podcast_id":"s",
        "show_title":"Calm Show","artwork_url":"/api/v1/podcasts/s/artwork?v=1","title":"Twelve","length_ms":$length,"downloaded":${delivery != "enclosure"},
        "published_at":"2026-11-07T05:00:00Z","season":2,"episode_number":12,"episode_type":"bonus",
        "stream_url":"/api/v1/podcast-episodes/e/stream?n=$asked","delivery":"$delivery","progress":{"position_ms":$position,"finished":false}}"""

    private class Rig(val test: TestScope, val answer: (Int) -> String) {
        val calls = mutableListOf<String>()
        var asked = 0
        val output = Output { test.currentTime }
        val api = Phone { method, path, body, _ ->
            calls.add("$method $path" + (body?.let { " $it" } ?: ""))
            when {
                path == "profiles" -> "[]"
                path.startsWith("podcast-episodes/e?") -> answer(asked++)
                path.endsWith("/chapters") -> """{"source":"feed","chapters":[{"start_ms":0,"title":"Hello"},{"start_ms":20000,"title":"Main"}],"error":null}"""
                method == "PUT" -> """{"position_ms":${Json.parseToJsonElement(body!!).jsonObject["position_ms"] ?: 0},"finished":false}"""
                "/artwork" in path -> "cGlj"
                else -> """{"session_id":"s"}"""
            }
        }
        suspend fun open(): BookPlayer {
            api.restore("""{"token":"fixture"}""")
            val episode = api.episode("e")
            return BookPlayer(api, episode.asBook(api.chapters("e").asChapters()), "https://h", output, test.backgroundScope, episode = episode, clock = { test.currentTime })
        }
        fun after(ms: Long) { test.advanceTimeBy(ms); test.runCurrent() }
    }

    @Test fun chaptersThatArriveWhilePlayingAreUsed() = runTest {
        val rig = Rig(this) { episode(delivery = "file", position = 25_000) }
        rig.api.restore("""{"token":"fixture"}""")
        val episode = rig.api.episode("e")
        val player = BookPlayer(rig.api, episode.asBook(), "https://h", rig.output, backgroundScope, episode = episode, clock = { currentTime })
        player.play(); rig.after(1000)
        assertNull(player.chapter)
        player.learned(rig.api.chapters("e").asChapters())
        assertEquals("Main" to 60_000L, player.chapter?.let { it.title to it.endMs })
        assertTrue(rig.output.shown.startsWith("Main "), rig.output.shown)
        assertEquals(1, rig.output.loads.size, "it plays on")
    }

    @Test fun anEpisodeKeepsItsOwnPlaceAndSession() = runTest {
        val rig = Rig(this) { episode(position = 25_000) }
        val player = rig.open()
        rig.calls.clear()
        player.play(); rig.after(1000); player.pause(); rig.after(1)
        assertEquals("https://h/api/v1/podcast-episodes/e/stream?n=0 @25000", rig.output.loads.single(), "a publisher's address isn't asked for a copy")
        assertTrue(rig.calls.none { it.startsWith("HEAD") || "audiobooks" in it || "item_id" in it }, "${rig.calls}")
        assertTrue(rig.calls.any { it.startsWith("PUT podcast-episodes/e/progress") }, "${rig.calls}")
        assertTrue(rig.calls.any { it.startsWith("POST playback/start") && "\"episode_id\":\"e\"" in it }, "${rig.calls}")
        assertTrue("GET podcasts/s/artwork?v=1" in rig.calls)
        assertEquals("Main 6000/40000", rig.output.shown.replace(Regex("^Main \\d+"), "Main 6000"))
        assertEquals(15, rig.output.back)
    }

    @Test fun aLongerFileThanTheFeedSaysPlaysToItsEnd() = runTest {
        val rig = Rig(this) { episode(position = 55_000) }
        val player = rig.open()
        rig.output.length = 90_000
        player.play(); rig.after(20_000)
        assertTrue(player.position in 74_000..75_000, "${player.position}")
        assertEquals(90_000, player.book.durationMs)
        assertEquals(90_000, player.chapter?.endMs)
        rig.output.events!!.ended(); rig.after(1)
        assertEquals(90_000, player.position)
        assertTrue(rig.calls.any { it.startsWith("PUT") && "\"finished\":true" in it }, "${rig.calls}")
    }

    @Test fun anUnknownLengthStillPlaysSeeksAndSleeps() = runTest {
        val rig = Rig(this) { episode(length = "null") }
        val player = BookPlayer(rig.api.also { it.restore("""{"token":"fixture"}""") }, rig.api.episode("e").asBook(), "https://h", rig.output,
            backgroundScope, episode = rig.api.episode("e"), clock = { currentTime })
        player.play(); player.sleepAtEndOfChapter(); rig.after(5000)
        assertTrue(player.playing)
        player.skip(30); rig.after(1000)
        assertTrue(player.position in 34_000..36_000, "${player.position}")
        assertTrue(rig.output.shown.endsWith("/0"), rig.output.shown)
        assertTrue(rig.calls.none { "duration_ms" in it }, "${rig.calls}")
    }

    @Test fun tellsHowLongAnEpisodeWasPlayedOnTheClock() = runTest {
        val rig = Rig(this) { episode() }
        val played = mutableListOf<Long>()
        val player = BookPlayer(rig.api.also { it.restore("""{"token":"fixture"}""") }, rig.api.episode("e").asBook(), "https://h", rig.output,
            backgroundScope, speed = 2.0, episode = rig.api.episode("e"), clock = { currentTime }, heard = { episode, ms -> assertEquals("e", episode.id); played += ms })
        player.play(); rig.after(5000)
        player.pause(); rig.after(60_000)
        assertEquals(5000, played.sum(), "not 10 s, and no pause")
    }

    @Test fun anExpiredAddressIsAskedForAgainWithItsChapters() = runTest {
        val rig = Rig(this) { episode(asked = it) }
        val player = rig.open()
        player.play(); rig.after(2000)
        rig.output.events!!.failed(); rig.after(1)
        assertTrue(rig.output.loads.last().startsWith("https://h/api/v1/podcast-episodes/e/stream?n=1 @"), "${rig.output.loads}")
        assertEquals(listOf("Hello", "Main"), player.book.chapters!!.map { it.title })
        assertEquals(20_000, player.chapter?.endMs)
    }

    @Test fun saysWhatIsKnownAboutAnEpisodeAndAShow() {
        val wire = Json { ignoreUnknownKeys = true }
        val read = wire.decodeFromString<Episode>(episode(length = "3540000"))
        assertEquals("7 Nov 2026 · 59 min · S2 · E12 · Bonus", read.facts)
        assertEquals("49 min left", read.copy(publishedAt = null, season = null, episodeNumber = null, episodeType = "full",
            progress = BookProgress(600_000, false)).facts)
        assertEquals("1 episode", Show("s", "S", episodeCount = 1).counts)
        assertEquals("9 episodes · 1 in progress · 3 played", Show("s", "S", episodeCount = 9, inProgressCount = 1, finishedCount = 3).counts)
    }

    private fun text(source: String?) = feedNotes(source).joinToString("") { it.text }

    @Test fun notesKeepTextAndSafeLinksOnly() {
        assertEquals("One & two\n\n• a\n• b\n\nEnd", text("<p>One &amp;\n two</p><ul><li>a</li><li>b</li></ul><div>End</div>"))
        assertEquals("Hi there", text("<style>p{}</style>Hi<script>alert('<p>x</p>')</script> <img src=https://t.example/x.gif>there<!-- no <b> -->"))
        assertEquals("1 < 2\nnext", text("1 < 2\nnext"), "plain text keeps its lines")
        assertEquals("It’s 😀 &unknown;", text("It&#8217;s &#x1F600; &unknown;"))
        assertEquals("", text(null))
        assertEquals(listOf(Note("site", "https://a.example/?a=1&b=2")), feedNotes("""<a class='x>y' href="https://a.example/?a=1&amp;b=2">site</a>"""))
        listOf("javascript:alert(1)", "file:///etc", "/relative", "parlour://x").forEach { address ->
            assertEquals(listOf(Note("x")), feedNotes("<a href=\"$address\">x</a>"), address)
        }
        val broken = "<a " + "x".repeat(200_000)
        assertEquals(broken, text(broken), "a tag that never ends is text")
        assertTrue(text("<a '".repeat(20_000)).isNotEmpty())
        assertNull(feedNotes("""<a data-href="https://a.example">x</a>""").single().link)
    }
}
