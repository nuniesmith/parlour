import androidx.compose.runtime.*
import parlour.api.*

internal fun counted(count: Int, one: String) = if (count == 1) "1 $one" else "$count ${one}s"

/** The profile's playlists that a library lists, and an audiobooks library's shared collections. [kind]: "videos"
 *  for films and shows, whose libraries all list the same ones (D189). */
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

/** What a playlist of this kind holds. */
internal fun held(libraryKind: String) = when (libraryKind) { "podcasts" -> "episode"; "music" -> "song"; "videos" -> "title"; else -> "book" }
internal fun oneHeld(libraryKind: String) = if (libraryKind == "videos") "a film or an episode" else held(libraryKind).let { if (it == "episode") "an $it" else "a $it" }

/** "3 episodes · 1 h 20 min" */
internal val Playlist.counts get() = listOfNotNull(counted(itemCount, held(libraryKind)),
    durationMs.takeIf { it > 0 }?.let { spokenLength(it) }).joinToString(" · ")

internal fun bookCount(count: Int) = counted(count, "book")

/** Where Play starts: the first one not watched to its end, or the first. */
internal val List<Video>.toPlay get() = find { it.userState?.played != true || (it.userState.positionMs ?: 0) > 0 } ?: firstOrNull()

/** "Harbour · S1:E2 · 12 min left": a playlist's line under a title, as on the web. */
internal val Video.entryLine get() = listOfNotNull(seriesTitle ?: year?.toString(), episodeLabel,
    durationMs?.let { length -> userState?.positionMs?.takeIf { it > 0 }?.let { "${spokenLength(length - it)} left" } } ?: runtime(durationMs),
    "Watched".takeIf { userState?.played == true }).joinToString(" · ")

/** This plan as part of the playlist it plays from (D189): the title after it there follows, a film too,
 *  and also for a profile that has autoplay off. */
internal fun Plan.within(list: List<Video>): Plan {
    val at = list.indexOfFirst { it.id == itemId }
    return if (nextPart != null || at < 0) this else copy(nextEpisode = list.getOrNull(at + 1), autoplayNext = true)
}

/** Every entry's id with the one at [index] moved by [by] places. */
internal fun List<PlaylistEntry>.moved(index: Int, by: Int): List<String> {
    val order = map { it.id }.toMutableList()
    order.add((index + by).coerceIn(0, lastIndex), order.removeAt(index))
    return order
}
