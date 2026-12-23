import androidx.compose.runtime.*
import kotlinx.coroutines.delay
import parlour.api.*
import kotlin.math.roundToInt

internal const val LIBRARY_PAGE = 60

/** Percent-encodes everything but unreserved characters, as UTF-8. */
internal fun queryValue(text: String) = text.encodeToByteArray().joinToString("") { byte ->
    val char = (byte.toInt() and 0xff).toChar()
    if (char in 'a'..'z' || char in 'A'..'Z' || char in '0'..'9' || char in "-._~") char.toString()
    else "%" + (byte.toInt() and 0xff).toString(16).uppercase().padStart(2, '0')
}

/** A library's titles, loaded a page at a time. */
class LibraryTitles(private val load: suspend (sort: String, unwatched: Boolean, after: String?) -> List<Video>) {
    var sort by mutableStateOf("title")
        private set
    var unwatched by mutableStateOf(false)
        private set
    var done by mutableStateOf(false)
        private set
    val videos = mutableStateListOf<Video>()

    fun show(sort: String = this.sort, unwatched: Boolean = this.unwatched) {
        this.sort = sort
        this.unwatched = unwatched
        videos.clear()
        done = false
    }

    suspend fun more() {
        val sort = sort
        val unwatched = unwatched
        val after = videos.lastOrNull()?.id
        val page = load(sort, unwatched, after)
        // The order changed, or another load got here first.
        if (sort != this.sort || unwatched != this.unwatched || after != videos.lastOrNull()?.id) return
        videos.addAll(page)
        done = page.size < LIBRARY_PAGE
    }
}

/** Search as you type. */
class Finder(private val search: suspend (String) -> Browse) {
    var query by mutableStateOf("")
    var results by mutableStateOf<Browse?>(null)
        private set
    /** What [results] answers; it trails [query] while someone types. */
    var answered by mutableStateOf("")
        private set

    suspend fun settle() {
        val asked = query.trim()
        if (asked == answered) return
        if (asked.length < 2) {
            results = null
            answered = ""
            return
        }
        delay(300)
        val found = search(asked)
        if (asked != query.trim()) return
        results = found
        answered = asked
    }
}

internal val Browse.foundNothing get() =
    items.isNullOrEmpty() && episodes.isNullOrEmpty() && podcasts.isNullOrEmpty() && channels.isNullOrEmpty() && stations.isNullOrEmpty() && people.orEmpty().all { it.items.isEmpty() }

/** The item whose poster stands for this one: an episode row names its show. */
internal val Video.posterId get() = posterItemId ?: id.takeIf { hasPoster == true }

internal val Video.hasBackdrop get() =
    images.orEmpty().any { it.kind == "backdrop" && it.path.isNotEmpty() && !it.path.startsWith("pending:") }

internal val Video.episodeLabel get() = episodeNumber?.takeIf { kind == "episode" }?.let { episode ->
    listOfNotNull(seasonNumber?.let { "S$it" }, "E$episode").joinToString(":")
}

/** "2024 · PG-13 · ★ 7.8 · 1h 42m", with only what is known. */
internal val Video.facts: String get() {
    val stars = voteAverage?.takeIf { it > 0 }?.let { (it * 10).roundToInt() }
    val minutes = files.orEmpty().firstNotNullOfOrNull { it.durationMs }?.let { (it / 60_000).toInt() }?.takeIf { it > 0 }
    return listOfNotNull(episodeLabel, year?.toString(), contentRating, stars?.let { "★ ${it / 10}.${it % 10}" },
        minutes?.let { if (it < 60) "${it}m" else "${it / 60}h ${it % 60}m" }).joinToString(" · ")
}
