import androidx.compose.runtime.*
import kotlinx.coroutines.delay
import parlour.api.*

/** The ways to look at an audiobooks library, as on the web (D168). [find]: what its search box looks for. */
internal enum class BookView(val find: String? = null) {
    Home, Books("Title, author, narrator or series"), Series("Series name"), Authors("Author name"), Collections
}

/** How its books can be listed: the server's word, and the reader's. */
internal val BOOK_SORTS = listOf("title" to "Title", "added" to "Recently added", "recent" to "Recently listened")

/** What its shelves are called there. Home, with other libraries' rows beside them, says audiobooks. */
internal val SHELF_LABELS = RAIL_LABELS + mapOf("recently_added_books" to "Recently added", "discover_books" to "Discover")

/** An audiobooks library: its shelves, or its books once someone looks for one. */
@Stable
internal class BookLibrary(val id: String) {
    val lists = Lists(id, "audiobooks")
    var view by mutableStateOf(BookView.Home)
    var sort by mutableStateOf(BOOK_SORTS.first())
    var query by mutableStateOf("")
    var shelves by mutableStateOf<Shelves?>(null)
    var books by mutableStateOf<List<Book>?>(null)
    var series by mutableStateOf<List<Series>?>(null)
    var authors by mutableStateOf<List<Author>?>(null)

    suspend fun load(api: Phone) {
        val asked = query.trim()
        if (view.find != null && asked.isNotEmpty()) delay(300)
        when (view) {
            BookView.Home -> shelves = api.shelves(id)
            BookView.Books -> books = api.books(id, asked, sort.first)
            BookView.Series -> series = api.series(id, asked)
            BookView.Authors -> authors = api.authors(id, asked)
            BookView.Collections -> {} // They load themselves.
        }
    }
}

internal val Shelves.empty get() = listOf(continueListening, continueSeries, recentlyAdded, recentSeries, discover, listenAgain, newestAuthors).all { it.isNullOrEmpty() }

/** An open book, and its bookmarks. The player has its own copy while it plays. */
@Stable
internal class BookPage(book: Book) {
    var book by mutableStateOf(book)
    var bookmarks by mutableStateOf<List<Bookmark>>(emptyList())
    var error by mutableStateOf<String?>(null)
}

internal val Book.byline get() = authors.joinToString(", ")
internal val Book.timeLeft get() = spokenLength(durationMs - (progress?.positionMs ?: 0)) + " left"

/** "Finished", what is left, or the length. */
internal val Book.heardLine get() = if (progress?.finished == true) "Finished" else if (resumePosition > 0) timeLeft else runtime(durationMs).orEmpty()

/** "42%", on Continue listening. */
internal val Book.percent get() = if (durationMs > 0) "${(progress?.positionMs ?: 0) * 100 / durationMs}%" else null

/** What a grid says of it: who wrote it, and how long it is. */
internal val Book.lines get() = listOfNotNull(byline, runtime(durationMs))
