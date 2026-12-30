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

/** What a library's grid shows, and in which order. Null leaves a filter off. */
data class TitleFilter(
    val sort: String = "title", val unwatched: Boolean = false, val favorite: Boolean = false,
    val kind: String? = null, val genre: String? = null, val rating: String? = null, val year: Int? = null,
    /** Start at this letter; only the title order has them. */
    val from: Char? = null,
) {
    val cleared get() = TitleFilter(sort)
    val narrowed get() = copy(from = null) != cleared

    /** What an empty list says. */
    val nothing get() = when (this) {
        cleared -> "No titles here yet."
        cleared.copy(unwatched = true) -> "Everything here is watched."
        cleared.copy(favorite = true) -> "No favourites here yet."
        cleared.copy(from = from) -> "Nothing from $from on."
        else -> "Nothing matches. Try clearing a filter."
    }

    val query get() = "sort=$sort" + (if (unwatched) "&unwatched=true" else "") + (if (favorite) "&favorite=true" else "") + (if (from != null && sort == "title") "&from=$from" else "") +
        listOf("kind" to kind, "genre" to genre, "rating" to rating, "year" to year?.toString())
            .joinToString("") { (name, value) -> if (value == null) "" else "&$name=${queryValue(value)}" }
}

/** What the page of a library of films or shows lists: its films' collections (D187) and the playlists (D189) too. */
enum class TitleView { All, Collections, Playlists }

/** A library's titles, loaded a page at a time. */
class LibraryTitles(library: String, private val choices: suspend () -> LibraryFilters, private val load: suspend (TitleFilter, after: String?) -> List<Video>) {
    var filter by mutableStateOf(TitleFilter())
        private set
    /** What there is to filter by, once known. */
    var filters by mutableStateOf<LibraryFilters?>(null)
        private set
    var view by mutableStateOf(TitleView.All)
    internal val lists = Lists(library, "videos")
    /** Whether the letters down the side lead anywhere. */
    internal val lettered get() = view == TitleView.All && filter.sort == "title"
    var done by mutableStateOf(false)
        private set
    val videos = mutableStateListOf<Video>()

    fun show(filter: TitleFilter) {
        if (filter == this.filter) return
        this.filter = filter
        videos.clear()
        done = false
    }

    /** [video] was watched or marked since it was listed. */
    fun learned(video: Video) {
        val index = videos.indexOfFirst { it.id == video.id }
        if (index >= 0) videos[index] = videos[index].copy(userState = video.userState, unwatchedEpisodes = video.unwatchedEpisodes,
            available = video.available)
    }

    suspend fun loadFilters() { if (filters == null) filters = choices() }

    suspend fun more() {
        val filter = filter
        val after = videos.lastOrNull()?.id
        val page = load(filter, after)
        // The filter changed, or another load got here first.
        if (filter != this.filter || after != videos.lastOrNull()?.id) return
        videos.addAll(page)
        done = page.size < LIBRARY_PAGE
    }
}

/** Search as you type. [listen] looks in podcast transcripts, once the rest is in. */
class Finder(private val listen: (suspend (String) -> List<TranscriptHit>)? = null, private val search: suspend (String) -> Browse) {
    var query by mutableStateOf("")
    var results by mutableStateOf<Browse?>(null)
        private set
    /** What podcasts said; null until it is known. */
    var said by mutableStateOf<List<TranscriptHit>?>(null)
        private set
    /** What [results] answers; it trails [query] while someone types. */
    var answered by mutableStateOf("")
        private set

    suspend fun settle() {
        val asked = query.trim()
        if (asked.length < 2) {
            results = null
            said = null
            answered = ""
            return
        }
        if (asked != answered) {
            delay(300)
            val found = search(asked)
            if (asked != query.trim()) return
            results = found
            said = null
            answered = asked
        }
        if (said == null && listen != null) {
            val hits = listen(asked)
            if (asked == query.trim()) said = hits
        }
    }
}

/** The profile's last searches, the same on every device. One counts once
 *  something it found was opened, not while someone types. */
class RecentSearches(private val api: Phone) {
    var all by mutableStateOf<List<RecentSearch>>(emptyList())
        private set

    suspend fun load() { all = api.recentSearches() }
    /** The server refuses longer ones. */
    suspend fun add(query: String) { if (query.length in 2..200) all = api.searched(query) }

    /** A null [id] forgets them all. After a failure too, the list is read again: another device may have been first. */
    suspend fun forget(id: String?) { try { api.forgetSearch(id) } finally { load() } }
}

/** What to offer while nothing is typed yet. */
internal fun RecentSearches.offered(finder: Finder) = if (finder.query.trim().length < 2) all else emptyList()

internal val Browse.foundNothing get() =
    items.isNullOrEmpty() && episodes.isNullOrEmpty() && podcasts.isNullOrEmpty() && channels.isNullOrEmpty() && stations.isNullOrEmpty() &&
        music?.run { artists.isNullOrEmpty() && albums.isNullOrEmpty() && tracks.isNullOrEmpty() } != false && people.orEmpty().all { it.items.isEmpty() }

/** The item whose poster stands for this one: an episode row names its show. */
internal val Video.posterId get() = posterItemId ?: id.takeIf { hasPoster == true }

/** "2", or "1–2" for a file that holds several episodes (D134). */
internal val Video.episodeNumbers get() = episodeNumber?.let { first -> episodeNumberEnd?.let { "$first–$it" } ?: "$first" }

/** The day a dated episode aired (D157). */
private val Video.aired get() = airedOn?.let(::shortDate)

/** "2. Pilot" in a season's list, or "5 Mar 2024 · Ann". */
internal val Video.listed get() = aired?.let { named } ?: listOfNotNull(episodeNumbers, title).joinToString(". ")

/** "S1:E2 · Pilot". A dated episode without a title of its own is called by its date, once. */
internal val Video.named get() = listOfNotNull(episodeLabel, title).distinct().joinToString(" · ")

internal val Video.episodeLabel get() = aired ?: episodeNumbers?.takeIf { kind == "episode" }?.let { episode ->
    listOfNotNull(seasonNumber?.let { "S$it" }, "E$episode").joinToString(":")
}

private val Video.stars get() = voteAverage?.takeIf { it > 0 }?.let { (it * 10).roundToInt() }?.let { "★ ${it / 10}.${it % 10}" }

/** "2024 · PG-13 · ★ 7.8 · 1 h 42 min", with only what is known. */
internal val Video.facts get() = listOfNotNull(episodeLabel, year?.toString(), contentRating, stars,
    runtime(files.orEmpty().firstNotNullOfOrNull { it.durationMs })).joinToString(" · ")

/** Under its name on a tile, as on the web: which episode or extra, else its facts, else what it is. */
internal val Video.tileLine get() = if (what != null) listOfNotNull(what.takeIf { it != title }, runtime(durationMs)).joinToString(" · ")
    else if (seriesTitle != null) named
    else listOfNotNull(year?.toString(), stars, contentRating).joinToString(" · ").ifEmpty { kind.replaceFirstChar { it.uppercase() } }

/** Its page has other titles on it, whose ticks and places can change. */
internal val Video.withOthers get() = !children.isNullOrEmpty() || !extras.isNullOrEmpty() || collection != null

/** Play goes on from where a film or an episode was left, also on a second viewing (D183). */
internal val Video.playLabel get() = if (available == false) "Unavailable" else if ((userState?.positionMs ?: 0) > 0) "Resume" else "Play"

internal fun runtime(ms: Long?) = ms?.takeIf { it > 0 }?.let(::spokenLength)

/** "Final Cut", or "Standard" for the plain film (D158). */
internal val Edition.title get() = name ?: "Standard"
internal val Edition.label get() = listOfNotNull(title, runtime(durationMs)).joinToString(" · ")

/** The edition Play opens and Download keeps: the one [picked], else the one on this device, else the
 *  one last played. Null when there is nothing to choose; without the server, what is here plays. */
internal fun Video.edition(picked: String?, keep: Keep?, offline: Boolean): Edition? {
    val all = if (offline) emptyList() else editions.orEmpty()
    return all.find { it.fileId == picked } ?: all.find { it.fileId == keep?.edition(id) } ?: all.find { it.selected == true } ?: all.firstOrNull()
}
