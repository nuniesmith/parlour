import kotlinx.coroutines.*
import kotlinx.coroutines.test.*
import parlour.api.*
import kotlin.test.*

@OptIn(ExperimentalCoroutinesApi::class)
class FindingTest {
    private fun video(id: String) = Video(id = id, title = id, kind = "movie")

    @Test fun libraryPagesContinueUntilAShortOne() = runTest {
        val asked = mutableListOf<String?>()
        val titles = LibraryTitles("l", { error("not asked") }) { _, after ->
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
        val titles = LibraryTitles("l", { error("not asked") }) { filter, _ -> if (filter.sort == "title") old.await() else listOf(video(filter.query)) }
        val late = launch { titles.more() }
        runCurrent()
        titles.show(titles.filter.copy(sort = "year"))
        titles.show(titles.filter.copy(unwatched = true, genre = "Drama"))
        titles.more()
        old.complete(listOf(video("old")))
        late.join()
        assertEquals(listOf("sort=year&unwatched=true&genre=Drama"), titles.videos.map { it.id })
        // Choosing what is already shown keeps the titles.
        titles.show(titles.filter.copy(genre = "Drama"))
        assertEquals(1, titles.videos.size)
    }

    @Test fun filtersAreSentWithEveryPageAndClearKeepsTheOrder() = runTest {
        val paths = mutableListOf<String>()
        val phone = Phone { _, path, _, _ -> paths.add(path); if (path == "profiles") "[]" else if (path.endsWith("filters"))
            """{"kinds":["movie"],"genres":["Sci-Fi & Fantasy"],"ratings":["PG-13"],"years":[2024,1999]}""" else "[]" }
        phone.restore("""{"token":"fixture"}""")
        paths.clear()
        val all = phone.filters("l")
        val filter = TitleFilter(sort = "added", favorite = true, kind = "movie", genre = all.genres.single(), rating = all.ratings.single(), year = all.years.last())
        phone.library("l", filter, "v")
        assertEquals(listOf("libraries/l/filters",
            "libraries/l/items?sort=added&favorite=true&kind=movie&genre=Sci-Fi%20%26%20Fantasy&rating=PG-13&year=1999&limit=60&after=v"), paths)
        assertTrue(filter.narrowed)
        assertEquals(TitleFilter(sort = "added"), filter.cleared)
        assertFalse(filter.cleared.narrowed)
    }

    @Test fun anEmptyListSaysWhy() {
        val all = TitleFilter(sort = "title")
        assertEquals("No titles here yet.", all.nothing)
        assertEquals("Everything here is watched.", all.copy(unwatched = true).nothing)
        assertEquals("No favourites here yet.", all.copy(favorite = true).nothing)
        assertEquals("Nothing matches. Try clearing a filter.", all.copy(unwatched = true, favorite = true).nothing)
        assertEquals("Nothing from Z on.", all.copy(from = 'Z').nothing)
        assertFalse(all.copy(from = 'Z').narrowed, "Clear is for filters")
    }

    @Test fun aLetterStartsTheTitleOrderAndWatchedTitlesKeepTheirPlace() = runTest {
        val at = TitleFilter(genre = "Drama", from = 'H')
        assertEquals("sort=title&from=H&genre=Drama", at.query)
        assertEquals("sort=year&genre=Drama", at.copy(sort = "year").query)
        val titles = LibraryTitles("l", { error("not asked") }) { _, _ -> listOf(video("a"), video("b").copy(year = 1999)) }
        titles.more()
        titles.learned(Video(id = "b", title = "b", kind = "movie", userState = UserState(played = true, isFavorite = false)))
        titles.learned(video("elsewhere"))
        assertEquals(listOf("a" to null, "b" to true), titles.videos.map { it.id to it.userState?.played })
        assertEquals(1999, titles.videos.last().year)
    }

    @Test fun playSaysWhetherItResumes() {
        fun label(played: Boolean, position: Long) = video("a").copy(userState = UserState(played, false, position)).playLabel
        assertEquals("Resume", label(false, 60_000))
        assertEquals("Resume", label(true, 60_000), "a second viewing")
        assertEquals("Play", label(true, 0))
        assertEquals("Play", label(false, 0))
        assertEquals("Unavailable", video("a").copy(available = false).playLabel)
    }

    @Test fun recentSearchesAreOfferedUntilSomethingIsTyped() = runTest {
        val sent = mutableListOf<String>()
        var stored = listOf("tides", "dune")
        val recent = RecentSearches(Phone(token = "fixture") { method, path, body, _ ->
            if (method != "GET") sent += listOfNotNull(method, path, body).joinToString(" ")
            if (method == "DELETE") { stored = stored - "dune"; throw Gone() }
            stored.joinToString(",", "[", "]") { """{"id":"$it-id","query":"$it"}""" }
        })
        val finder = Finder { Browse() }
        recent.load()
        assertEquals(listOf("tides", "dune"), recent.offered(finder).map { it.query })
        finder.query = "du"
        assertTrue(recent.offered(finder).isEmpty())
        recent.add("a"); recent.add("x".repeat(201))
        assertTrue(sent.isEmpty(), "the server refuses these")
        recent.add("""say "hi"""")
        assertFailsWith<Gone> { recent.forget("dune-id") }
        assertEquals(listOf("""POST search/recent {"query":"say \"hi\""}""", "DELETE search/recent/dune-id"), sent)
        assertEquals(listOf("tides"), recent.all.map { it.query }, "another device was first")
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
        assertEquals("S1:E2–3", episode.copy(episodeNumberEnd = 3).episodeLabel)
        assertEquals("2. Pilot", episode.listed)
        // D157: named by its day, and not twice.
        val dated = episode.copy(seasonNumber = 2024, episodeNumber = 305, airedOn = "2024-03-05")
        assertEquals("5 Mar 2024 · Pilot", dated.named)
        assertEquals("5 Mar 2024", dated.copy(title = "5 Mar 2024").listed)
        assertFalse(found.foundNothing)
        assertTrue(found.copy(episodes = emptyList()).foundNothing)
    }

    /** D186 */
    @Test fun someonesPageGroupsAndCountsTheirTitles() = runTest {
        val paths = mutableListOf<String>()
        val phone = Phone { _, path, _, _ ->
            paths.add(path)
            if (path == "profiles") "[]" else """{"id":"p","name":"Ann","photo":null,"items":[{"id":"b","kind":"audiobook","title":"Tides"},
                {"id":"m2","kind":"movie","title":"Two"},{"id":"s","kind":"series","title":"Bay"},{"id":"m1","kind":"movie","title":"One"}]}"""
        }
        phone.restore("""{"token":"fixture"}""")
        val person = phone.person("p")
        assertEquals("people/p", paths.last())
        assertEquals(listOf("Films" to listOf("m2", "m1"), "Shows" to listOf("s"), "Books" to listOf("b")), person.shelves.map { (name, titles) -> name to titles.map { it.id } })
        assertEquals("2 films · 1 show · 1 book", person.counts)
    }

    @Test fun factsShowOnlyWhatIsKnown() {
        assertEquals("", video("a").facts)
        assertEquals("2024 · PG-13 · ★ 8.0 · 1 h 43 min", video("a").copy(year = 2024, contentRating = "PG-13", voteAverage = 7.96,
            files = listOf(MediaFile(), MediaFile(durationMs = 6_150_000))).facts)
        assertEquals("45 min", video("a").copy(voteAverage = 0.0, files = listOf(MediaFile(durationMs = 2_700_000))).facts)
    }
}
