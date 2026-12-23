import androidx.compose.runtime.*
import parlour.api.*

/** What can be asked for. Films and shows are found on TMDB; a book is asked for by name. */
internal val ASK_KINDS = listOf("movie" to "Movies", "series" to "TV shows", "ebooks" to "Ebooks", "audiobooks" to "Audiobooks")

internal val String.isBook get() = this == "ebooks" || this == "audiobooks"

private fun named(title: String, season: Int) = if (season > 0) "$title · Season $season" else title

internal val TitleRequest.label get() = named(title, season)
internal val RequestAlert.label get() = named(title, season)

/** "Ebook · No releases" */
internal val TitleRequest.standing get() = listOfNotNull(
    when (bookKind) { "ebooks" -> "Ebook"; "audiobooks" -> "Audiobook"; else -> null },
    status.replace('-', ' ').replaceFirstChar { it.uppercase() }).joinToString(" · ")

/** The poster at the size a phone needs; the server names the original. */
internal val Candidate.poster get() = posterUrl?.replace("/original/", "/w342/")

/** A title to ask for, and the seasons chosen. */
internal class Wish(val kind: String, val title: Candidate, val owned: Boolean) {
    /** Null while they load. */
    var seasons by mutableStateOf<List<Int>?>(null)
        private set
    var chosen by mutableStateOf<Set<Int>>(emptySet())
        private set

    /** Asked for from this page. Opened again, a show offers its other seasons. */
    var sent by mutableStateOf(false)

    val ready get() = kind == "movie" || chosen.isNotEmpty()

    suspend fun load(api: Phone) { if (kind == "series" && seasons == null) seasons = api.seasons(title.providerId) }

    fun toggle(season: Int) { chosen = if (season in chosen) chosen - season else chosen + season }
}

/** Discover, the profile's requests, and news of the ones that arrived. */
internal class Asking(private val api: Phone) {
    /** Worldwide picks by kind, kept until Discover is opened again. */
    var picks by mutableStateOf<Map<String, List<DiscoverRow>>>(emptyMap())
        private set
    var browsing by mutableStateOf("movie")

    var kind by mutableStateOf("movie")
        private set
    var query by mutableStateOf("")
    var found by mutableStateOf<TitleSearch?>(null)
        private set
    var requests by mutableStateOf<List<TitleRequest>?>(null)
        private set
    var alerts by mutableStateOf<List<RequestAlert>>(emptyList())
        private set
    /** Asked for since signing in, by kind and TMDB id. */
    var sent by mutableStateOf<Set<Pair<String, Long>>>(emptySet())
        private set

    fun done(wish: Wish) = wish.sent || wish.kind == "movie" && "movie" to wish.title.providerId in sent

    fun forgetPicks() { picks = emptyMap() }

    suspend fun discover(kind: String) { if (kind !in picks) { val rows = api.discover(kind); picks = picks + (kind to rows) } }

    fun choose(kind: String) { this.kind = kind; found = null }

    fun type(text: String) { query = text.take(200); found = null }

    /** Looks a film or show up, or asks for a book straight away. True once a book is asked for. */
    suspend fun submit(): Boolean {
        val asked = query.trim()
        if (!kind.isBook) { found = api.titles(kind, asked); return false }
        api.requestBook(kind, asked)
        query = ""
        load()
        return true
    }

    suspend fun ask(wish: Wish) {
        api.request(wish.kind, wish.title.providerId, wish.chosen.sorted())
        wish.sent = true
        sent = sent + (wish.kind to wish.title.providerId)
    }

    suspend fun load() { requests = api.requests() }

    suspend fun news() { alerts = api.alerts() }

    suspend fun dismiss() { api.dismiss(alerts); alerts = emptyList() }
}
