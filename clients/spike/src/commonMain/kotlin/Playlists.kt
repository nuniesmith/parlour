import androidx.compose.runtime.*
import parlour.api.BookCollection
import parlour.api.Playlist
import parlour.api.PlaylistEntry

internal fun counted(count: Int, one: String) = if (count == 1) "1 $one" else "$count ${one}s"

/** The profile's playlists in one library, and an audiobooks library's shared collections. */
@Stable
internal class Lists(val library: String, val kind: String) {
    val books get() = kind == "audiobooks"
    var playlists by mutableStateOf<List<Playlist>?>(null)
    var collections by mutableStateOf<List<BookCollection>>(emptyList())

    suspend fun load(api: Phone) {
        if (books) collections = api.collections(library)
        playlists = api.playlists(library)
    }
}

/** What a playlist in a library of this kind holds. */
internal fun held(libraryKind: String) = when (libraryKind) { "podcasts" -> "episode"; "music" -> "song"; else -> "book" }
internal fun oneHeld(libraryKind: String) = held(libraryKind).let { if (it == "episode") "an $it" else "a $it" }

/** "3 episodes · 1 h 20 min" */
internal val Playlist.counts get() = listOfNotNull(counted(itemCount, held(libraryKind)),
    durationMs.takeIf { it > 0 }?.let { spokenLength(it) }).joinToString(" · ")

internal fun bookCount(count: Int) = counted(count, "book")

/** Every entry's id with the one at [index] moved by [by] places. */
internal fun List<PlaylistEntry>.moved(index: Int, by: Int): List<String> {
    val order = map { it.id }.toMutableList()
    order.add((index + by).coerceIn(0, lastIndex), order.removeAt(index))
    return order
}
