import androidx.compose.runtime.*
import kotlinx.coroutines.delay
import parlour.api.*

/** The ways to look at a music library. [find]: what its search box looks for. */
enum class MusicView(val label: String, val find: String? = null) {
    Albums("Albums", "Album title"), Artists("Artists", "Artist name"), Songs("Songs", "Song title"), Playlists("Playlists"),
}

internal val ALBUM_SORTS = listOf("title" to "Title", "artist" to "Artist", "year" to "Newest", "added" to "Recently added", "played" to "Recently played")
internal val SONG_SORTS = listOf("title" to "Title", "played" to "Recently played", "most_played" to "Most played")

/** What a music library shows, and in which order. [genre] narrows its albums, [liked] its songs. */
data class MusicFilter(val view: MusicView = MusicView.Albums, val query: String = "", val albumSort: String = "title",
                       val songSort: String = "title", val genre: String? = null, val liked: Boolean = false) {
    /** Why the list is empty. */
    val nothing get() = when {
        query.isNotBlank() || view == MusicView.Albums && genre != null -> "Nothing matches."
        view == MusicView.Songs && liked -> "No liked songs yet."
        view == MusicView.Songs && songSort != "title" || view == MusicView.Albums && albumSort == "played" -> "Nothing played yet."
        else -> "No music yet."
    }
}

/** A music library, loaded a page at a time. */
class MusicLibrary(private val api: Phone, val id: String, filter: MusicFilter = MusicFilter()) {
    var filter by mutableStateOf(filter)
        private set
    /** They load themselves. */
    internal val lists = Lists(id, "music")
    var genres by mutableStateOf<List<String>>(emptyList())
        private set
    var done by mutableStateOf(false)
        private set
    /** How many pages are in. */
    var pages by mutableStateOf(0)
        private set
    val albums = mutableStateListOf<Album>()
    val artists = mutableStateListOf<MusicArtist>()
    val songs = mutableStateListOf<Song>()

    fun show(filter: MusicFilter) {
        if (filter == this.filter) return
        this.filter = filter
        albums.clear(); artists.clear(); songs.clear()
        pages = 0
        done = filter.view == MusicView.Playlists
    }

    suspend fun loadGenres() { if (genres.isEmpty()) genres = api.musicGenres(id).map { it.name } }

    suspend fun more() {
        val asked = filter
        val page = pages
        if (page == 0 && asked.query.isNotBlank()) delay(300)
        val offset = page * MUSIC_PAGE
        // A scan between two pages can move an entry into both.
        fun <T> MutableList<T>.join(got: List<T>, id: (T) -> String) {
            if (asked != filter || page != pages) return
            val have = map(id).toSet()
            addAll(got.filter { id(it) !in have })
            pages++
            done = got.size < MUSIC_PAGE || asked.view == MusicView.Artists
        }
        when (asked.view) {
            MusicView.Albums -> albums.join(api.albums(id, asked.query, asked.albumSort, asked.genre, offset)) { it.id }
            MusicView.Artists -> artists.join(api.artists(id, asked.query)) { it.id }
            MusicView.Playlists -> done = true
            MusicView.Songs -> songs.join(api.songs(id, asked.query, asked.songSort, asked.liked, offset = offset)) { it.id }
        }
    }

    /** Songs in no order, from what the filter shows. The text narrows albums
     *  by their own title, so it counts only among songs. */
    suspend fun shuffled() = if (filter.view == MusicView.Songs) api.songs(id, filter.query, "random", filter.liked)
        else api.songs(id, sort = "random", genre = filter.genre)
}

/** The hearts, as this profile left them since the lists were loaded. */
class Likes(private val api: Phone) {
    private val changed = mutableStateMapOf<String, Boolean>()

    fun has(song: Song) = changed[song.id] ?: song.isFavorite
    fun has(album: Album) = changed[album.id] ?: album.isFavorite

    suspend fun set(id: String, liked: Boolean) { changed[id] = api.mark(id, favorite = liked).isFavorite }
}

internal fun albumCount(count: Int) = if (count == 1) "1 album" else "$count albums"
internal fun songCount(count: Int) = if (count == 1) "1 song" else "$count songs"

/** "2019 · 11 songs · 43 min", with only what is known. */
internal val Album.facts get() = listOfNotNull(year?.toString(), songCount(trackCount), spokenLength(durationMs)).joinToString(" · ")

/** "Disc 2" before each disc's first song, when there are several. */
internal fun List<Song>.discs(): Map<String, String> {
    if (map { it.disc ?: 1 }.distinct().size < 2) return emptyMap()
    return filterIndexed { i, song -> i == 0 || (song.disc ?: 1) != (this[i - 1].disc ?: 1) }.associate { it.id to "Disc ${it.disc ?: 1}" }
}

/** What the song playing says (D153). It goes along with the queue. */
@Stable
class LyricsPage {
    var song by mutableStateOf<String?>(null)
        private set
    /** Null until loaded, and empty when the song has none. */
    var lines by mutableStateOf<List<Passage>?>(null)
        private set
    /** Keep the line being sung in sight, until someone looks elsewhere. */
    var follow by mutableStateOf(true)
    /** The line the remote is on, and the one it should go to. */
    var at: Int? = null
    var aim by mutableStateOf<Int?>(null)

    val timed get() = lines.orEmpty().any { it.startMs != null }

    /** The line being sung, or -1. */
    fun now(player: MusicPlayer) = if (player.song?.id == song) lines?.spokenAt(player.position) ?: -1 else -1

    suspend fun load(api: Phone, id: String) {
        if (id != song) { song = id; lines = null; follow = true; at = null; aim = null }
        if (lines == null) lines = api.lyrics(id)
    }
}
