import kotlinx.coroutines.test.runTest
import parlour.api.PlaylistEntry
import kotlin.test.*

class PlaylistsTest {
    @Test fun changesNameTheRightRoutesAndEntries() = runTest {
        val calls = mutableListOf<String>()
        val list = """{"id":"p","library_id":"l","library_name":"Pods","library_kind":"podcasts","name":"Drive","description":null,"item_count":2,
            "duration_ms":4800000,"contains":true,"covers":["/api/v1/podcasts/s/artwork?v=1"],"items":[
            {"id":"x","kind":"episode","episode":{"id":"e","podcast_id":"s","library_id":"l","show_title":"Calm","title":"One","downloaded":true,
             "stream_url":"/api/v1/x","delivery":"file","progress":{"position_ms":0,"finished":false}}},
            {"id":"y","kind":"book","book":{"id":"b","library_id":"l","title":"Tides","authors":["Ann"],"duration_ms":1}},
            {"id":"z","kind":"track","track":{"id":"w","library_id":"l","album_id":"al","album":"Tides","title":"Low Water","artists":[],"has_cover":false,
             "is_favorite":false,"file_id":"f","stream_url":"/api/v1/stream/f"}}]}"""
        val api = Phone("android", plays = { "flac" }) { method, path, body, _ ->
            calls.add("$method $path" + (body?.let { " $it" } ?: ""))
            when { path == "profiles" -> "[]"; path.startsWith("playlists?") -> "[$list]"
                method == "DELETE" -> """{"playlist_deleted":true}"""; else -> list }
        }
        api.restore("""{"token":"fixture"}""")
        calls.clear()
        assertTrue(api.playlists("l", episode = "e").single().contains!!)
        val entries = api.playlist("p").items!!
        assertEquals("One", entries[0].episode?.title)
        assertEquals("Tides", entries[1].book?.title)
        assertEquals("Low Water", entries[2].track?.title)
        api.createPlaylist("l", "A \"b\"")
        api.renamePlaylist("p", "New", "")
        api.addToPlaylist("p", null, "e")
        api.addToPlaylist("p", "b", null)
        api.addToPlaylist("p", null, null, "al")
        api.orderPlaylist("p", entries.moved(0, 1))
        assertTrue(api.removeFromPlaylist("p", "x"))
        assertEquals(listOf(
            "GET playlists?library_id=l&episode_id=e", "GET playlists/p?client=android&plays=flac",
            """POST playlists {"library_id":"l","name":"A \"b\""}""", """PATCH playlists/p {"name":"New","description":""}""",
            """POST playlists/p/items {"episode_id":"e"}""", """POST playlists/p/items {"item_id":"b"}""", """POST playlists/p/items {"album_id":"al"}""",
            """PUT playlists/p/items {"items":["y","x","z"]}""", "DELETE playlists/p/items/x"), calls)
        assertEquals("2 episodes · 1 h 20 min", api.playlist("p").counts)
        assertEquals("1 book", api.playlist("p").copy(itemCount = 1, durationMs = 0, libraryKind = "audiobooks").counts)
        assertEquals("2 songs · 1 h 20 min", api.playlist("p").copy(libraryKind = "music").counts)
    }

    @Test fun movingKeepsEveryEntryAndStopsAtTheEnds() {
        val entries = listOf("a", "b", "c", "d").map { PlaylistEntry(it) }
        assertEquals("a c b d", entries.moved(1, 1).joinToString(" "))
        assertEquals("b a c d", entries.moved(1, -1).joinToString(" "))
        assertEquals("a b c d", entries.moved(0, -1).joinToString(" "))
        assertEquals("a b c d", entries.moved(3, 1).joinToString(" "))
    }
}
