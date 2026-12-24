import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.*
import kotlinx.serialization.json.*
import parlour.api.Song
import kotlin.test.*

@OptIn(kotlinx.coroutines.ExperimentalCoroutinesApi::class)
class MusicTest {
    private fun album(id: Int) = """{"id":"$id","library_id":"m","title":"Album $id","artists":[],"has_cover":false,"track_count":1,"duration_ms":60000,"is_favorite":false}"""

    private suspend fun library(answer: suspend (String) -> String) =
        MusicLibrary(Phone { _, path, _, _ -> if (path == "profiles") "[]" else answer(path) }.also { it.restore("""{"token":"fixture"}""") }, "m")

    /** The server's second page starts one early: an album came in between. */
    @Test fun pagesFollowEachOtherWithoutRepeatingAnAlbum() = runTest {
        val library = library { path ->
            when (val offset = path.substringAfter("offset=").toInt()) { 0 -> 0..99; 100 -> 99..198; else -> { assertEquals(200, offset); 199..205 } }
                .joinToString(",", "[", "]", transform = ::album)
        }
        repeat(2) { library.more(); assertFalse(library.done) }
        library.more()
        assertTrue(library.done)
        assertEquals((0..205).map { it.toString() }, library.albums.map { it.id })
    }

    @Test fun anAnswerToAnEarlierFilterIsDropped() = runTest {
        val late = CompletableDeferred<Unit>()
        val library = library { path -> if ("genre=Folk%20%26%20Blues" in path) "[${album(2)}]" else { late.await(); "[${album(1)}]" } }
        backgroundScope.launch { library.more() }
        runCurrent()
        library.show(library.filter.copy(genre = "Folk & Blues"))
        library.more()
        late.complete(Unit); runCurrent()
        assertEquals(listOf("2"), library.albums.map { it.id })
        assertEquals(1, library.pages)
    }

    @Test fun aDeviceSaysWhichFormatsItFoundItPlays() = runTest {
        val asked = mutableListOf<String>()
        val phone = Phone("android", "fixture", { "flac" }) { _, path, _, _ -> asked += path; "[]" }
        phone.songs("m")
        assertTrue(asked.single().endsWith("&client=android&plays=flac"), asked.single())
    }

    @Test fun discsAreNamedOnlyWhenThereAreSeveral() {
        fun song(id: String, disc: Int?): Song = Json.decodeFromString(
            """{"id":"$id","album_id":"a","album":"A","title":"T","artists":[],"disc":$disc,"has_cover":false,"is_favorite":false,"file_id":"f","stream_url":"/s"}""")
        assertEquals(mapOf("a" to "Disc 1", "c" to "Disc 2"), listOf(song("a", null), song("b", 1), song("c", 2), song("d", 2)).discs())
        assertEquals(emptyMap(), listOf(song("a", null), song("b", 1)).discs())
    }
}
