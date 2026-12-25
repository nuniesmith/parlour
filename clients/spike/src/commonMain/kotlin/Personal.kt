import androidx.compose.runtime.*
import kotlinx.serialization.json.*
import parlour.api.*

/** Home's rows in the default order, by the ids the server knows them by. */
internal val RAIL_LABELS = linkedMapOf(
    "libraries" to "Libraries", "continue_watching" to "Continue watching", "next_up" to "Next up", "on_now" to "On now", "recommendations" to "Recommendations",
    "recently_added" to "Recently added", "latest" to "Latest in each library", "continue_listening" to "Continue listening",
    "continue_series" to "Continue series", "recently_added_books" to "Recently added audiobooks", "recent_series" to "Recent series",
    "discover_books" to "Discover audiobooks", "listen_again" to "Listen again", "newest_authors" to "Newest authors")

/** The server refuses to hide this one. */
internal const val ALWAYS_SHOWN = "continue_listening"

/** The web's colours, by a name to read aloud. */
internal val PROFILE_COLORS = listOf("#7c5cbf" to "Purple", "#2f7fc4" to "Blue", "#3d9970" to "Green", "#c4512f" to "Orange",
    "#b03a6b" to "Pink", "#8a6d2f" to "Gold", "#4d8091" to "Teal")

internal const val MOST_GENRES = 5

internal val SIGNALS = listOf("up" to "Thumbs up", "down" to "Thumbs down", "not_interested" to "Not interested")

/** The rails to show, in the profile's order; one a newer server added is left out. */
internal val Personal?.rails get() = this?.viewer?.homeRails?.filter { it.visible }?.map { it.id }?.filter { it in RAIL_LABELS } ?: RAIL_LABELS.keys.toList()

internal fun List<HomeRail>.shifted(index: Int, by: Int) = toMutableList().apply { add((index + by).coerceIn(0, lastIndex), removeAt(index)) }.toList()

internal val RecommendationRow.title get() = when (kind) {
    "top" -> "Top picks based on $seed"
    "because" -> "Because you watched $seed"
    "genres" -> "Your genres: $seed"
    "trending" -> "Trending worldwide"
    else -> "Top rated in your library"
}

/** What the profile likes and prefers. */
internal class Personal(private val api: Phone, viewer: Viewer) {
    var viewer by mutableStateOf(viewer)
        private set
    var feedback by mutableStateOf<Map<String, String>>(emptyMap())
        private set
    var rows by mutableStateOf<List<RecommendationRow>>(emptyList())
        private set
    /** Offered until there is enough to go on without them. */
    var genres by mutableStateOf<List<GenrePick>>(emptyList())
        private set
    /** Home's rows no longer match what was marked, rated or chosen. */
    var stale by mutableStateOf(true)
        private set
    /** Counts what was watched or marked, for the pages under the one it happened on. */
    var changes by mutableIntStateOf(0)
        private set

    fun changed() { stale = true; changes++ }

    suspend fun load() {
        feedback = api.feedback()
        rows = if ("recommendations" in rails) api.recommendations() else emptyList()
        genres = if (rows.any { it.kind == "popular" }) api.genres() else emptyList()
        stale = false
    }

    suspend fun rate(id: String, signal: String?) {
        api.feedback(id, signal)
        feedback = if (signal == null) feedback - id else feedback + (id to signal)
        stale = true
    }

    suspend fun toggle(genre: String) {
        val picks = genres.filter { it.selected != (it.genre == genre) }.map { it.genre }
        api.genres(picks)
        genres = genres.map { it.copy(selected = it.genre in picks) }
        rows = api.recommendations()
    }

    suspend fun save(fields: JsonObjectBuilder.() -> Unit) {
        viewer = api.change(viewer.id, buildJsonObject(fields))
        stale = true
    }

    suspend fun arrange(rails: List<HomeRail>) = save {
        putJsonArray("home_rails") { rails.forEach { addJsonObject { put("id", it.id); put("visible", it.visible) } } }
    }

    /** [field]: "audio_lang" or "subtitle_lang". Blank means no preference. */
    suspend fun language(field: String, language: String) = save {
        if (language.isBlank()) put("clear_$field", true) else put(field, language.trim())
    }
}

/** Related titles, or the server's plainer list for one that has no recommendations. */
internal suspend fun related(api: Phone, video: Video): List<Video>? =
    if (video.kind != "movie" && video.kind != "series") video.similar.orEmpty()
    else try { api.recommendations(video.id).firstOrNull()?.items.orEmpty() }
    catch (e: kotlinx.coroutines.CancellationException) { throw e }
    catch (_: Exception) { video.similar.orEmpty() }

/** What a show's Play button opens: the episode this profile watches next. */
internal suspend fun upNext(api: Phone, video: Video): Video? =
    if (video.kind != "series") null
    else try { api.nextEpisodes(video.id).firstOrNull() }
    catch (e: kotlinx.coroutines.CancellationException) { throw e }
    catch (_: Exception) { null }
