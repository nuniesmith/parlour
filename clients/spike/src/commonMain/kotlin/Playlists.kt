import parlour.api.Playlist
import parlour.api.PlaylistEntry

internal fun counted(count: Int, one: String) = if (count == 1) "1 $one" else "$count ${one}s"

/** "3 episodes · 1 h 20 min" */
internal val Playlist.counts get() = listOfNotNull(counted(itemCount, if (libraryKind == "podcasts") "episode" else "book"),
    durationMs.takeIf { it > 0 }?.let { spokenLength(it) }).joinToString(" · ")

internal fun bookCount(count: Int) = counted(count, "book")

/** Every entry's id with the one at [index] moved by [by] places. */
internal fun List<PlaylistEntry>.moved(index: Int, by: Int): List<String> {
    val order = map { it.id }.toMutableList()
    order.add((index + by).coerceIn(0, lastIndex), order.removeAt(index))
    return order
}
