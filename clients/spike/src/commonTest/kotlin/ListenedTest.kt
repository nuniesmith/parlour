import kotlinx.coroutines.test.runTest
import kotlin.test.*

class ListenedTest {
    private fun phone(calls: MutableList<String>, answer: String) = Phone { _, path, _, _ ->
        calls.add(path)
        if (path == "profiles") "[]" else answer
    }

    @Test fun seriesNameTheirAuthorsOnceAndEachBooksPlace() = runTest {
        val calls = mutableListOf<String>()
        val api = phone(calls, """{"id":"s","library_id":"l","name":"Tides","book_count":3,"finished_count":1,"cover_book_id":null,"books":[
            {"id":"1","title":"One","authors":["Ann","Bo"],"duration_ms":1,"author_refs":[{"id":"a","name":"Ann"},{"id":"b","name":"Bo"}],
             "series":[{"id":"other","name":"X","sequence":"9"},{"id":"s","name":"Tides","sequence":"1.5"}]},
            {"id":"2","title":"Two","authors":["Bo"],"duration_ms":1,"author_refs":[{"id":"b","name":"Bo"}],"series":[{"id":"s","name":"Tides","sequence":null}]}]}""")
        api.restore("""{"token":"fixture"}""")
        val series = api.series("s")
        assertEquals("3 books · 1 finished", series.counts)
        assertEquals(listOf("a", "b"), series.authors.map { it.id })
        assertEquals(listOf("Book 1.5", null), series.books!!.map { it.placeIn("s") })
        assertEquals("series/s", calls.last())
    }

    @Test fun listsAndHistoryAskForTheRightPage() = runTest {
        val calls = mutableListOf<String>()
        val api = phone(calls, "[]")
        api.restore("""{"token":"fixture"}""")
        calls.clear()
        api.series("l", ""); api.series("l", "a&b"); api.authors("l", "é")
        assertEquals(listOf("series?library_id=l", "series?library_id=l&q=a%26b", "authors?library_id=l&q=%C3%A9"), calls)

        val history = phone(calls, """{"sessions":[{"id":"x","item_id":null,"episode_id":"e","show_title":"Calm","title":"One","started_at":"2026-12-20T10:00:00.123456Z",
            "start_position_ms":5000,"position_ms":60000,"duration_ms":60000,"listened_ms":55900,"client_name":"Parlour iOS","device_name":null,"live":false}],
            "next_before":"2026-12-20T10:00:00+00:00"}""")
        history.restore("""{"token":"fixture"}""")
        calls.clear()
        val page = history.sessions()
        history.sessions(page.nextBefore)
        assertEquals(listOf("listening/sessions?limit=30", "listening/sessions?limit=30&before=2026-12-20T10%3A00%3A00%2B00%3A00"), calls)
        val session = page.sessions.single()
        assertEquals("Calm · One", session.name)
        assertEquals("0:05 to 1:00 (end) · 55 s", session.span)
        assertEquals("Parlour iOS", session.device)
    }

    @Test fun daysWithoutListeningCountAsZero() = runTest {
        val calls = mutableListOf<String>()
        val api = phone(calls, """{"time_zone":"America/Toronto","total_ms":9,"sessions":2,"days_listened":2,"today_ms":0,
            "days":[{"date":"2026-12-22","listened_ms":7},{"date":"2026-12-01","listened_ms":2}],"books":[],"shows":[]}""")
        api.restore("""{"token":"fixture"}""")
        assertEquals(listOf(0L, 7L, 0L), api.listening("America/Toronto").on(listOf("2026-12-23", "2026-12-22", "2026-12-21")))
        assertEquals("listening/stats?tz=America%2FToronto", calls.last())
    }

    @Test fun lengthsAreRoundedToTheMinuteAsOnTheWeb() {
        assertEquals(listOf("0 s", "59 s", "1 min", "1 min", "2 min", "1 h", "2 h 5 min"),
            listOf(0L, 59_999, 60_000, 89_999, 90_000, 3_599_999, 7_500_000).map(::spokenLength))
        assertEquals(listOf("MF", "UK", "P", ""), listOf("Mara Finch", "ursula  k. le guin", "Plato", "").map(::initials))
    }
}
