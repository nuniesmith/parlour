import kotlinx.coroutines.test.runTest
import parlour.api.*
import kotlin.test.*

class PersonalTest {
    private val rails = listOf("next_up", "libraries", "from_a_newer_server", "continue_listening").map { HomeRail(it, true) }

    private suspend fun personal(calls: MutableList<String>, viewer: Viewer = Viewer("p", "Alex", false, homeRails = rails), rows: String = "[]"): Personal {
        val api = Phone { method, path, body, _ ->
            calls.add("$method $path" + (body?.let { " $it" } ?: ""))
            when {
                path == "profiles" -> "[]"
                method == "PATCH" -> """{"id":"p","name":"Changed","has_pin":false}"""
                path == "feedback" -> """{"a":"up"}"""
                path == "recommendations" -> rows
                path == "recommendations/genres" -> """[{"genre":"Drama","selected":true},{"genre":"Horror","selected":false},{"genre":"War","selected":true}]"""
                else -> ""
            }
        }
        api.restore("""{"token":"fixture"}""")
        calls.clear()
        return Personal(api, viewer)
    }

    @Test fun homeFollowsTheProfilesOrderAndHiddenRows() = runTest {
        val hidden = rails.map { if (it.id == "libraries") it.copy(visible = false) else it }
        assertEquals(listOf("next_up", "continue_listening"), personal(mutableListOf(), Viewer("p", "Alex", false, homeRails = hidden)).rails)
        assertEquals("libraries", (null as Personal?).rails.first())
        assertEquals(listOf("libraries", "next_up"), rails.shifted(0, 1).take(2).map { it.id })
        assertEquals(rails, rails.shifted(0, -1))
        assertEquals(rails, rails.shifted(3, 1))
    }

    @Test fun hiddenRecommendationsAreNotCountedAsServed() = runTest {
        val calls = mutableListOf<String>()
        personal(calls).load()
        assertEquals(listOf("GET feedback"), calls)
    }

    @Test fun genresAreOfferedOnlyWithoutTasteAndTogglingKeepsTheRest() = runTest {
        val calls = mutableListOf<String>()
        val popular = personal(calls, Viewer("p", "Alex", false), """[{"kind":"popular","seed":null,"items":[{"id":"v","kind":"movie","title":"Bay","impression":"i"}]}]""")
        popular.load()
        assertEquals("i", popular.rows.single().items.single().impression)
        popular.toggle("Horror")
        popular.toggle("Drama")
        assertEquals(listOf("""PUT recommendations/genres ["Drama","Horror","War"]""", """PUT recommendations/genres ["Horror","War"]"""), calls.filter { it.startsWith("PUT") })
        val known = personal(calls, Viewer("p", "Alex", false), """[{"kind":"because","seed":"Bay","items":[]}]""")
        known.load()
        assertEquals("Because you watched Bay", known.rows.single().title)
        assertTrue(known.genres.isEmpty())
    }

    @Test fun ratingAgainClearsAndPreferencesSendOnlyWhatChanged() = runTest {
        val calls = mutableListOf<String>()
        val own = personal(calls)
        own.load()
        own.rate("b", "not_interested")
        own.rate("a", null)
        assertEquals(mapOf("b" to "not_interested"), own.feedback)
        assertTrue(own.stale)
        own.language("audio_lang", " de ")
        own.language("subtitle_lang", " ")
        own.arrange(rails.take(1))
        assertEquals(listOf("""PUT items/b/feedback {"signal":"not_interested"}""", "DELETE items/a/feedback",
            """PATCH profiles/p {"audio_lang":"de"}""", """PATCH profiles/p {"clear_subtitle_lang":true}""",
            """PATCH profiles/p {"home_rails":[{"id":"next_up","visible":true}]}"""), calls.drop(1))
        assertEquals("Changed", own.viewer.name)
    }
}
