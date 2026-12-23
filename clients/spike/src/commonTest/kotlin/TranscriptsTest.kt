import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.*
import parlour.api.*
import kotlin.test.*

@OptIn(ExperimentalCoroutinesApi::class)
class TranscriptsTest {
    @Test fun theSpokenPassageIsTheLastTimedOneThatHasStarted() {
        val passages = listOf(null, 1000L, null, 5000L).map { Passage(text = "x", startMs = it) }
        assertEquals(listOf(-1, -1, 1, 1, 3, 3), listOf(0L, 999, 1000, 4999, 5000, 900_000).map { passages.spokenAt(it) })
        assertEquals(-1, listOf(Passage(text = "x")).spokenAt(5))
    }

    @Test fun aHitOpensItsOwnTranscriptAndOthersTheReadersLanguage() {
        fun one(id: String, language: String?, ready: Boolean = true) = Transcript(id = id, language = language, ready = ready, timed = true)
        val all = listOf(one("a", "en", ready = false), one("b", "es"), one("c", "en-GB"))
        assertEquals("b", all.pick("b", listOf("en-US"))?.id)
        assertEquals("c", all.pick(null, listOf("fr", "en-US"))?.id)
        assertEquals("b", all.pick("a", listOf("fr"))?.id, "one not fetched is never opened")
        assertNull(all.take(1).pick("a", listOf("en")))
    }

    @Test fun aSupportLinkNamesItsSite() {
        fun site(url: String) = FundingLink(url = url).site
        assertEquals("example.com", site("https://www.example.com/support?a=1"))
        assertEquals("real.example", site("https://bank.example@real.example/x"), "not what comes before the @")
        assertEquals("example.com:8443", site("https://example.com:8443?next=https://other.example/"))
    }

    @Test fun searchAsksWhatWasSaidAfterTheTitlesAndAgainWhenThatFails() = runTest {
        val asked = mutableListOf<String>()
        var broken = true
        val finder = Finder({ asked.add("said $it"); if (broken) error("offline"); emptyList() }) { asked.add("titles $it"); Browse() }
        finder.query = "tide"
        assertFails { finder.settle() }
        assertNotNull(finder.results, "the titles still show")
        assertNull(finder.said)
        broken = false
        finder.settle()
        assertEquals(emptyList(), finder.said)
        finder.settle()
        assertEquals(listOf("titles tide", "said tide", "said tide"), asked)
        finder.query = "t"
        finder.settle()
        assertNull(finder.said)
    }

    @Test fun transcriptsAreReadAndSearchedAsTheServerAnswers() = runTest {
        val paths = mutableListOf<String>()
        val api = Phone { _, path, _, _ ->
            paths.add(path)
            when {
                path == "profiles" -> "[]"
                "search" in path -> """[{"episode_id":"e","podcast_id":"p","show_title":"Calm","artwork_url":null,"title":"One","published_at":null,
                    "transcript_id":"t","passage":4,"start_ms":36500,"speaker":"Ann","mentions":2,"snippet":[{"text":"Lit","hit":true},{"text":" by","hit":false}]}]"""
                else -> """{"id":"t","episode_id":"e","passages":[{"start_ms":null,"end_ms":null,"speaker":null,"text":"Hi"}]}"""
            }
        }
        api.restore("""{"token":"fixture"}""")
        assertEquals("Hi", api.transcript("t").single().text)
        val hit = api.said("lit & whom").single()
        assertEquals(4 to 36_500L, hit.passage to hit.startMs)
        assertEquals(listOf("podcast-transcripts/t", "podcasts/transcript-search?q=lit%20%26%20whom"), paths.drop(1))
    }
}
