import kotlinx.coroutines.test.runTest
import parlour.api.*
import kotlin.test.*

class AskingTest {
    private suspend fun api(calls: MutableList<String>, fail: () -> Boolean = { false }) = Phone { method, path, body, _ ->
        calls.add("$method $path" + (body?.let { " $it" } ?: ""))
        if (fail()) error("refused")
        when {
            path == "profiles" -> "[]"
            path.startsWith("discover/") -> """[{"title":"Trending","items":[{"provider_id":7,"title":"Bay","year":null,"poster_url":"https://img.test/t/p/original/a.jpg"}]}]"""
            path.startsWith("requests/search") -> """{"results":[{"provider_id":7,"title":"Bay"}],"owned":[7]}"""
            path.startsWith("requests/seasons") -> "[1,2,3]"
            path == "requests/notifications" -> """[{"id":"n","title":"Bay","season":2}]"""
            path == "requests" && method == "GET" -> """[{"id":"r","title":"Bay","season":2,"status":"no-releases","book_kind":null},{"id":"b","title":"Emma","season":0,"status":"pending","book_kind":"ebooks"}]"""
            else -> ""
        }
    }.also { it.restore("""{"token":"fixture"}"""); calls.clear() }

    @Test fun aShowNeedsSeasonsAndSendsThemInOrder() = runTest {
        val calls = mutableListOf<String>()
        val api = api(calls)
        val asking = Asking(api)
        val wish = Wish("series", Candidate(7, "Bay"), owned = false)
        wish.load(api)
        assertFalse(wish.ready)
        listOf(3, 1, 2, 2).forEach(wish::toggle)
        assertTrue(wish.ready)
        asking.ask(wish)
        assertEquals("""POST requests {"kind":"series","tmdb_id":7,"seasons":[1,3]}""", calls.last())
        assertTrue(asking.done(wish))
        assertFalse(asking.done(Wish("series", wish.title, owned = false)), "the other seasons can still be asked for")
        // Films and shows have separate TMDB ids.
        assertTrue("series" to 7L in asking.sent)
        assertFalse("movie" to 7L in asking.sent)
    }

    @Test fun aFilmNeedsNoSeasonsAndARefusalIsNotSent() = runTest {
        val calls = mutableListOf<String>()
        var refuse = false
        val api = api(calls) { refuse }
        val asking = Asking(api)
        val wish = Wish("movie", Candidate(7, "Bay"), owned = false)
        wish.load(api)
        assertTrue(calls.isEmpty())
        refuse = true
        assertFails { asking.ask(wish) }
        assertTrue(asking.sent.isEmpty())
        refuse = false
        asking.ask(wish)
        assertEquals("""POST requests {"kind":"movie","tmdb_id":7,"seasons":[]}""", calls.last())
    }

    @Test fun booksAreAskedForByNameAndTitlesAreLookedUp() = runTest {
        val calls = mutableListOf<String>()
        val asking = Asking(api(calls))
        asking.type(" Bay & Co ")
        assertFalse(asking.submit())
        assertEquals("GET requests/search?kind=movie&q=Bay%20%26%20Co", calls.last())
        assertEquals(listOf(7L), asking.found?.owned)
        asking.choose("ebooks")
        assertNull(asking.found)
        assertTrue(asking.submit())
        assertEquals(listOf("""POST requests/books {"kind":"ebooks","title":"Bay & Co"}""", "GET requests"), calls.drop(1))
        assertEquals("", asking.query)
        assertEquals(listOf("Bay · Season 2" to "No releases", "Emma" to "Ebook · Pending"), asking.requests?.map { it.label to it.standing })
    }

    @Test fun picksAreKeptAndNewsStaysUntilDismissed() = runTest {
        val calls = mutableListOf<String>()
        var refuse = false
        val asking = Asking(api(calls) { refuse })
        asking.discover("movie")
        asking.discover("movie")
        assertEquals(listOf("GET discover/movie"), calls)
        assertEquals("https://img.test/t/p/w342/a.jpg", asking.picks.getValue("movie").single().items.single().poster)
        asking.news()
        assertEquals("Bay · Season 2", asking.alerts.single().label)
        refuse = true
        assertFails { asking.dismiss() }
        assertEquals(1, asking.alerts.size)
        refuse = false
        asking.dismiss()
        assertEquals("""DELETE requests/notifications ["n"]""", calls.last())
        assertTrue(asking.alerts.isEmpty())
    }
}
