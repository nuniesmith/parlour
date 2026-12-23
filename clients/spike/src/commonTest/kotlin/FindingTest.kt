import kotlinx.coroutines.*
import kotlinx.coroutines.test.*
import parlour.api.*
import kotlin.test.*

@OptIn(ExperimentalCoroutinesApi::class)
class FindingTest {
    private fun video(id: String) = Video(id = id, title = id, kind = "movie")

    @Test fun libraryPagesContinueUntilAShortOne() = runTest {
        val asked = mutableListOf<String?>()
        val titles = LibraryTitles { _, _, after ->
            asked.add(after)
            val start = after?.toInt()?.plus(1) ?: 0
            (start until minOf(start + LIBRARY_PAGE, 2 * LIBRARY_PAGE)).map { video("$it") }
        }
        repeat(2) { titles.more(); assertFalse(titles.done) }
        // The library ends exactly on a page, so only an empty page says so.
        titles.more()
        assertTrue(titles.done)
        assertEquals(listOf(null, "59", "119"), asked)
        assertEquals((0 until 120).map { "$it" }, titles.videos.map { it.id })
    }

    @Test fun aPageOfTheOldOrderIsDropped() = runTest {
        val old = CompletableDeferred<List<Video>>()
        val titles = LibraryTitles { sort, unwatched, _ -> if (sort == "title") old.await() else listOf(video("$sort-$unwatched")) }
        val late = launch { titles.more() }
        runCurrent()
        titles.show(sort = "year")
        titles.show(unwatched = true)
        titles.more()
        old.complete(listOf(video("old")))
        late.join()
        assertEquals(listOf("year-true"), titles.videos.map { it.id })
    }

    @Test fun searchWaitsForTypingToPauseAndForTwoCharacters() = runTest {
        val asked = mutableListOf<String>()
        val finder = Finder { asked.add(it); Browse(items = listOf(video(it))) }
        var effect: Job? = null
        for (text in listOf("d", "du", "dun", "dune ")) {
            effect?.cancel()
            finder.query = text
            effect = launch { finder.settle() }
            advanceTimeBy(200)
        }
        effect!!.join()
        assertEquals(listOf("dune"), asked)
        assertEquals("dune", finder.answered)
        finder.settle() // Back from a title: nothing to ask again.
        assertEquals(listOf("dune"), asked)
        finder.query = "d"
        finder.settle()
        assertNull(finder.results)
    }

    @Test fun searchSendsAnyTextAndReadsEpisodesAndPeople() = runTest {
        val paths = mutableListOf<String>()
        val phone = Phone { _, path, _, _ ->
            paths.add(path)
            if (path == "profiles") "[]" else """{"items":[],"episodes":[{"id":"e","kind":"episode","title":"Pilot","season_number":1,
                "episode_number":2,"series_title":"Harbour","has_poster":false,"poster_item_id":"s"}],
                "people":[{"id":"p","name":"Ann","items":[]}],"podcasts":[],"channels":[],"stations":[]}"""
        }
        phone.restore("""{"token":"fixture"}""")
        val found = phone.search("Amélie & 50%+")
        assertEquals("search?q=Am%C3%A9lie%20%26%2050%25%2B", paths.last())
        val episode = found.episodes!!.single()
        assertEquals("s", episode.posterId)
        assertEquals("S1:E2", episode.episodeLabel)
        assertFalse(found.foundNothing)
        assertTrue(found.copy(episodes = emptyList()).foundNothing)
    }

    @Test fun factsShowOnlyWhatIsKnown() {
        assertEquals("", video("a").facts)
        assertEquals("2024 · PG-13 · ★ 8.0 · 1h 42m", video("a").copy(year = 2024, contentRating = "PG-13", voteAverage = 7.96,
            files = listOf(MediaFile(), MediaFile(durationMs = 6_150_000))).facts)
        assertEquals("45m", video("a").copy(voteAverage = 0.0, files = listOf(MediaFile(durationMs = 2_700_000))).facts)
    }
}
