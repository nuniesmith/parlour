import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.delay
import parlour.api.*
import platform.Foundation.NSUserDefaults

private val GAP = 14.dp
private val SPEEDS = listOf(0.8, 1.0, 1.2, 1.5, 1.75, 2.0, 2.5, 3.0)

/** Speed is kept per book, on this phone (D35). */
internal fun savedSpeed(book: String) = NSUserDefaults.standardUserDefaults.doubleForKey("speed.$book").takeIf { it > 0 } ?: 1.0
/** Whether songs are played equally loud, on this device (D152). */
internal fun savedEven() = !NSUserDefaults.standardUserDefaults.boolForKey("music.uneven")
internal fun saveEven(on: Boolean) = NSUserDefaults.standardUserDefaults.setBool(!on, "music.uneven")
private fun saveSpeed(book: String, speed: Double) = NSUserDefaults.standardUserDefaults.setDouble(speed, "speed.$book")

/** The ways to look at an audiobooks library. [find]: what its search box looks for. */
internal enum class BookView(val label: String, val find: String? = null) {
    Shelves("Shelves"), Title("All books", "Title, author, narrator or series"), Added("Newest", Title.find), Recent("Last heard", Title.find),
    Series("Series", "Series name"), Authors("Authors", "Author name"), Lists("Playlists and collections"),
}

/** An audiobooks library: its shelves, or its books once someone looks for one. */
internal class BookLibrary(val id: String) {
    val lists = Lists(id, "audiobooks")
    var view by mutableStateOf(BookView.Shelves)
    var shelves by mutableStateOf<Shelves?>(null)
    var books by mutableStateOf<List<Book>?>(null)
    var series by mutableStateOf<List<Series>?>(null)
    var authors by mutableStateOf<List<Author>?>(null)
    var query by mutableStateOf("")

    suspend fun load(api: Phone) {
        val asked = query.trim()
        if (view.find != null && asked.isNotEmpty()) delay(300)
        when (view) {
            BookView.Shelves -> shelves = api.shelves(id)
            BookView.Series -> series = api.series(id, asked)
            BookView.Authors -> authors = api.authors(id, asked)
            BookView.Lists -> {} // They load themselves.
            else -> books = api.books(id, asked, view.name.lowercase())
        }
    }
}

/** An open book, and its bookmarks. The player has its own copy while it plays. */
internal class BookPage(book: Book) {
    var book by mutableStateOf(book)
    var bookmarks by mutableStateOf<List<Bookmark>>(emptyList())
    var error by mutableStateOf<String?>(null)
}

@Composable
internal fun BookCover(api: Phone, book: Book, modifier: Modifier, large: Boolean = false) =
    PosterCover(api, book.id.takeIf { book.hasCover == true }, book.title, modifier, large)

/** [book]: the one whose cover to show, if any has one. */
@Composable
internal fun PosterCover(api: Phone, book: String?, title: String, modifier: Modifier, large: Boolean = false) =
    SquareCover(artwork(if (large) "cover" else "poster", book) { api.poster(it, large) }, title, modifier)

/** [url]: a show's artwork, as the server names it. */
@Composable
internal fun ShowCover(api: Phone, url: String?, title: String, modifier: Modifier) =
    SquareCover(artwork("show", url, 600, api::picture), title, modifier)

@Composable
private fun SquareCover(picture: State<androidx.compose.ui.graphics.ImageBitmap?>, title: String, modifier: Modifier) {
    val image by picture
    Box(modifier.aspectRatio(1f).clip(RoundedCornerShape(10.dp)).background(Color(0xff354f49)), contentAlignment = Alignment.Center) {
        val cover = image
        if (cover != null) Image(cover, null, Modifier.fillMaxSize(), contentScale = ContentScale.Crop)
        else Text(title.take(1).uppercase(), style = MaterialTheme.typography.headlineLarge)
    }
}

private val Book.timeLeft get() = spokenLength(durationMs - (progress?.positionMs ?: 0)) + " left"

/** "Finished", what is left, or the length. */
internal val Book.heardLine get() = if (progress?.finished == true) "Finished" else if (resumePosition > 0) timeLeft else spokenLength(durationMs)

@Composable
private fun BookTile(api: Phone, book: Book, line: String, enabled: Boolean, modifier: Modifier, open: (Book) -> Unit) =
    Column(modifier.clickable(enabled = enabled) { open(book) }) {
        BookCover(api, book, Modifier.fillMaxWidth())
        Spacer(Modifier.height(8.dp))
        Text(book.title, style = MaterialTheme.typography.titleSmall, maxLines = 2, overflow = TextOverflow.Ellipsis)
        Text(line, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant,
            maxLines = 2, overflow = TextOverflow.Ellipsis)
    }

internal fun LazyListScope.bookShelf(api: Phone, title: String, books: List<Pair<Book, String>>, enabled: Boolean, open: (Book) -> Unit) =
    tileShelf(title, books) { (book, line), modifier -> BookTile(api, book, line, enabled, modifier, open) }

private fun <T> LazyListScope.tileShelf(title: String, all: List<T>, tile: @Composable (T, Modifier) -> Unit) {
    if (all.isEmpty()) return
    item { Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
        Text(title, style = MaterialTheme.typography.titleLarge)
        TileRow { items(all) { tile(it, Modifier.width(132.dp)) } }
    } }
}

internal val Book.byline get() = authors.joinToString(", ")

/** The shelves among [rails], in the order the profile chose. */
internal fun LazyListScope.bookShelves(api: Phone, shelves: Shelves, rails: List<String>, enabled: Boolean, open: (Book) -> Unit,
                                       openSeries: (String) -> Unit, openAuthor: (String) -> Unit) = rails.forEach { rail ->
    fun shelf(books: List<Book>?, line: (Book) -> String = { it.byline }) =
        bookShelf(api, RAIL_LABELS.getValue(rail), books.orEmpty().map { it to line(it) }, enabled, open)
    when (rail) {
        "continue_listening" -> shelf(shelves.continueListening) { it.timeLeft }
        "continue_series" -> bookShelf(api, RAIL_LABELS.getValue(rail), shelves.continueSeries.orEmpty().map { it.book to it.seriesName }, enabled, open)
        "recently_added_books" -> shelf(shelves.recentlyAdded)
        "recent_series" -> tileShelf(RAIL_LABELS.getValue(rail), shelves.recentSeries.orEmpty()) { series, modifier -> SeriesTile(api, series, enabled, modifier, openSeries) }
        "discover_books" -> shelf(shelves.discover)
        "listen_again" -> shelf(shelves.listenAgain)
        "newest_authors" -> tileShelf(RAIL_LABELS.getValue(rail), shelves.newestAuthors.orEmpty()) { author, modifier -> AuthorTile(author, enabled, modifier, openAuthor) }
    }
}

internal fun LazyListScope.bookLibrary(api: Phone, library: BookLibrary, rails: List<String>, columns: Int, enabled: Boolean, open: (Book) -> Unit,
                                       openSeries: (String) -> Unit, openAuthor: (String) -> Unit, showLists: () -> Unit) {
    item(key = "books") {
        var tries by remember { mutableStateOf(0) }
        var failed by remember { mutableStateOf(false) }
        // Runs again on coming back, so the shelves follow what was heard.
        LaunchedEffect(library.view, library.query, tries) {
            failed = false
            try { library.load(api) }
            catch (e: CancellationException) { throw e }
            catch (_: Exception) { failed = true }
        }
        Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
            // Wraps: scrolled sideways, the last chip is out of sight on a phone.
            FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                BookView.entries.forEach { view -> FilterChip(library.view == view, { library.view = view }, { Text(view.label) }) }
            }
            library.view.find?.let { find -> OutlinedTextField(library.query, { library.query = it }, Modifier.fillMaxWidth(),
                label = { Text(find) }, singleLine = true,
                trailingIcon = { if (library.query.isNotEmpty()) TextButton({ library.query = "" }) { Text("Clear") } }) }
            if (failed) Retry("Could not load this list.") { tries++ }
        }
    }
    fun none(yet: String, what: String) = item { Text(if (library.query.isBlank()) yet else "No $what matches that search.") }
    when (library.view) {
        BookView.Lists -> showLists()
        BookView.Shelves -> {
            val shelves = library.shelves ?: return
            bookShelves(api, shelves, rails, enabled, open, openSeries, openAuthor)
            if (shelves.continueListening.isEmpty() && shelves.recentlyAdded.isEmpty() && shelves.discover.isNullOrEmpty() && shelves.listenAgain.isNullOrEmpty())
                item { Text("Nothing on the shelves yet. See All books.") }
        }
        BookView.Series -> {
            val series = library.series ?: return
            if (series.isEmpty()) none("No series yet. They come from a book's folder or its tags.", "series")
            tileGrid(series, columns) { one, modifier -> SeriesTile(api, one, enabled, modifier, openSeries) }
        }
        BookView.Authors -> {
            val authors = library.authors ?: return
            if (authors.isEmpty()) none("No authors yet.", "author")
            tileGrid(authors, columns) { author, modifier -> AuthorTile(author, enabled, modifier, openAuthor) }
        }
        else -> {
            val books = library.books ?: return
            if (books.isEmpty()) none("No books yet.", "book")
            bookGrid(api, books, columns, enabled, open)
        }
    }
}

internal fun LazyListScope.bookGrid(api: Phone, books: List<Book>, columns: Int, enabled: Boolean, open: (Book) -> Unit,
                                    line: (Book) -> String = { it.byline }) =
    tileGrid(books, columns) { book, modifier -> BookTile(api, book, line(book), enabled, modifier, open) }

internal fun <T> LazyListScope.tileGrid(all: List<T>, columns: Int, tile: @Composable (T, Modifier) -> Unit) =
    items(all.chunked(columns)) { row ->
        Row(horizontalArrangement = Arrangement.spacedBy(GAP)) {
            row.forEach { one -> key(one) { tile(one, Modifier.weight(1f)) } }
            repeat(columns - row.size) { Spacer(Modifier.weight(1f)) }
        }
    }

/** Always in reach while a book is loaded. */
@Composable
internal fun MiniPlayer(api: Phone, player: BookPlayer, open: () -> Unit, close: () -> Unit) = MiniBar({
    val episode = player.episode
    if (episode == null) BookCover(api, player.book, Modifier.width(44.dp))
    else ShowCover(api, episode.artworkUrl, episode.showTitle, Modifier.width(44.dp))
}, player.book.title,
    if (player.preparing) "Preparing…" else if (player.book.durationMs > 0) spokenLength(player.book.durationMs - player.position) + " left" else clockTime(player.position),
    if (player.playing) "Pause" else "Play", player::toggle, open, close)

/** [wrong]: [line] says what went wrong, so all of it shows. */
@Composable
internal fun MiniBar(picture: @Composable () -> Unit, title: String, line: String, action: String, act: () -> Unit,
                     open: (() -> Unit)? = null, close: () -> Unit, wrong: Boolean = false) =
    Row(Modifier.fillMaxWidth().padding(vertical = 8.dp).clip(RoundedCornerShape(12.dp)).background(Color(0xff171921))
        .clickable(enabled = open != null) { open?.invoke() }.padding(8.dp), verticalAlignment = Alignment.CenterVertically) {
        picture()
        Column(Modifier.weight(1f).padding(horizontal = 10.dp)) {
            Text(title, style = MaterialTheme.typography.titleSmall, maxLines = 1, overflow = TextOverflow.Ellipsis)
            Text(line, style = MaterialTheme.typography.bodySmall, maxLines = if (wrong) 8 else 1, overflow = TextOverflow.Ellipsis,
                color = if (wrong) MaterialTheme.colorScheme.error else MaterialTheme.colorScheme.onSurfaceVariant)
        }
        TextButton(act) { Text(action) }
        TextButton(close, Modifier.semantics { contentDescription = "Close the player" }) { Text("✕") }
    }

@Composable
internal fun Picker(label: String, choices: List<Pair<String, () -> Unit>>, spoken: String = label, enabled: Boolean = true, filters: Boolean? = null) {
    var open by remember { mutableStateOf(false) }
    Box {
        if (filters != null) MenuChip(label, filters, spoken) { open = true }
        else OutlinedButton({ open = true }, Modifier.semantics { contentDescription = spoken }, enabled = enabled) { Text(label) }
        DropdownMenu(open, { open = false }) {
            choices.forEach { (name, choose) -> DropdownMenuItem({ Text(name) }, { open = false; choose() }) }
        }
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun Controls(player: BookPlayer) = Column(Modifier.fillMaxWidth().clip(RoundedCornerShape(12.dp)).background(Color(0xff171921)).padding(16.dp),
    verticalArrangement = Arrangement.spacedBy(8.dp)) {
    val book = player.book
    val chapter = player.chapter
    val start = chapter?.startMs ?: 0
    // 0: an episode whose length nobody knows yet.
    val length = ((chapter?.endMs ?: book.durationMs) - start).coerceAtLeast(0)
    var dragged by remember { mutableStateOf<Float?>(null) }
    val shown = dragged?.toLong() ?: (player.position - start).coerceIn(0, if (length > 0) length else Long.MAX_VALUE)
    Text(chapter?.title ?: book.title, style = MaterialTheme.typography.titleMedium)
    Slider(shown.toFloat(), { dragged = it }, Modifier.semantics { contentDescription = if (chapter == null) "Position" else "Position in the chapter" }, enabled = length > 0,
        valueRange = 0f..length.coerceAtLeast(1).toFloat(),
        onValueChangeFinished = { dragged?.let { player.seek(start + it.toLong()) }; dragged = null })
    Row {
        Text(clockTime(shown), Modifier.weight(1f), style = MaterialTheme.typography.bodySmall)
        if (chapter != null && book.durationMs > 0) Text(spokenLength(book.durationMs - player.position) + (if (player.episode == null) " left in the book" else " left in all"), style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant)
        Text(if (length > 0) "−" + clockTime(length - shown) else "", Modifier.weight(1f), style = MaterialTheme.typography.bodySmall, textAlign = androidx.compose.ui.text.style.TextAlign.End)
    }
    Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceEvenly, verticalAlignment = Alignment.CenterVertically) {
        OutlinedButton({ player.skip(-player.back) }, Modifier.semantics { contentDescription = "Back ${player.back} seconds" }) { Text("−${player.back} s") }
        Button(player::toggle) { Text(if (player.preparing) "Preparing…" else if (player.playing) "Pause" else "Play") }
        OutlinedButton({ player.skip(30) }, Modifier.semantics { contentDescription = "Forward 30 seconds" }) { Text("+30 s") }
    }
    if (player.away) Quiet("Parlour can't be reached. Your place is kept on this device and sent later.")
    if (player.preparing) Text("The server is converting this ${if (player.episode == null) "part of the book" else "episode"} for iPhone. It is kept once made.",
        style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
    FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        Picker("Speed ${player.speed}×", SPEEDS.map { "$it×" to { player.playAt(it); saveSpeed(player.episode?.podcastId ?: book.id, it) } })
        val left = player.sleepLeft
        Picker(if (player.sleepAtChapterEnd) (if (chapter == null) "Sleep: at the end" else "Sleep: end of chapter") else if (left != null) "Sleep in ${clockTime(left)}" else "Sleep timer",
            listOf("Off" to { player.sleepIn(null) }) + listOf(15, 30, 45, 60).map { "$it minutes" to { player.sleepIn(it) } } +
                listOf((if (chapter == null) "At the end" else "End of chapter") to { player.sleepAtEndOfChapter() }))
    }
    player.error?.let { Text(it, color = MaterialTheme.colorScheme.error) }
}

/** [change] runs a request and shows its error; [play] opens the player from a
 *  place in the book, or where it was left. [manage]: for admins. */
internal fun LazyListScope.book(api: Phone, page: BookPage, player: BookPlayer?, enabled: Boolean,
                                openSeries: (String) -> Unit, openAuthor: (String) -> Unit, play: (Long?) -> Unit, download: @Composable (Book) -> Unit, manage: WebAdmin?, change: (suspend () -> Unit) -> Unit) {
    val book = player?.book ?: page.book
    val here = player?.position ?: book.resumePosition
    item { Row(horizontalArrangement = Arrangement.spacedBy(GAP)) {
        BookCover(api, book, Modifier.width(130.dp), large = true)
        Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
            Text(book.title, style = MaterialTheme.typography.headlineSmall)
            book.subtitle?.let { Text(it, color = MaterialTheme.colorScheme.onSurfaceVariant) }
            book.authorRefs.orEmpty().forEach { NameLink(it.name, enabled) { openAuthor(it.id) } }
            book.series.orEmpty().forEach { NameLink(listOfNotNull(it.sequence?.let { place -> "Book $place of" }, it.name).joinToString(" "), enabled) { openSeries(it.id) } }
            listOfNotNull(
                book.narrators.orEmpty().joinToString(", ").takeIf { it.isNotEmpty() }?.let { "Read by $it" },
                listOfNotNull(book.year?.toString(), spokenLength(book.durationMs)).joinToString(" · "),
                "Finished".takeIf { book.progress?.finished == true },
            ).filter { it.isNotEmpty() }.forEach { Text(it, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant) }
        }
    } }
    val playable = book.available != false && !book.tracks.isNullOrEmpty()
    if (!playable) item { Text("This book's files are not available right now.", color = MaterialTheme.colorScheme.error) }
    else if (player != null) item(key = "controls") { Controls(player) }
    else item(key = "play") { Button({ play(null) }, Modifier.fillMaxWidth(), enabled = enabled) {
        Text(if (here > 0) "Resume at ${clockTime(here)}" else "Play")
    } }
    if (playable) item(key = "download") { download(book) }
    item(key = "manage") {
        fun progress(restart: Boolean = false, write: suspend () -> BookProgress) = change {
            val changed = book.copy(progress = write())
            page.book = changed
            player?.changed(changed, restart)
        }
        val finished = book.progress?.finished == true
        val hidden = book.progress?.hidden == true
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            Picker("More", listOfNotNull(
                // Un-finishing puts the place back to the start, as on the web.
                (if (finished) "Mark as not finished" else "Mark as finished") to { progress(finished) { api.progress(book.id, finished = !finished) } },
                "Start over" to { progress(true) { api.startOver(book.id); BookProgress(positionMs = 0, finished = false) } },
                if (finished || here == 0L) null else (if (hidden) "Show in Continue listening" else "Hide from Continue listening") to { progress { api.progress(book.id, hidden = !hidden) } },
                manage?.let { "Add to collection" to { it.open("book/${book.id}") } },
            ))
            AddToPlaylist(api, book.libraryId, book = book.id, enabled = enabled)
        }
    }
    book.overview?.let { item { Text(it) } }
    item(key = "bookmarks") {
        LaunchedEffect(page) {
            try { page.bookmarks = api.bookmarks(book.id) }
            catch (e: CancellationException) { throw e }
            catch (_: Exception) { page.error = "Could not load the bookmarks." }
        }
        var title by remember { mutableStateOf("") }
        var renaming by remember { mutableStateOf<Bookmark?>(null) }
        val field = remember { FocusRequester() }
        fun mark(write: suspend () -> Unit) = change { write(); page.bookmarks = api.bookmarks(book.id); page.error = null; title = ""; renaming = null }
        Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
            Text("Bookmarks", style = MaterialTheme.typography.titleLarge)
            page.error?.let { Text(it, color = MaterialTheme.colorScheme.error) }
            page.bookmarks.forEach { bookmark -> key(bookmark.id) {
                val name = bookmark.title.ifEmpty { "Bookmark" }
                Row(verticalAlignment = Alignment.CenterVertically) {
                    TextButton({ play(bookmark.positionMs) }, Modifier.weight(1f), enabled = enabled && playable) {
                        Text("${clockTime(bookmark.positionMs)}  $name", Modifier.fillMaxWidth(), maxLines = 2)
                    }
                    TextButton({ renaming = bookmark; title = bookmark.title; field.requestFocus() }, Modifier.semantics { contentDescription = "Rename $name" }, enabled = enabled) { Text("Rename") }
                    TextButton({ mark { api.deleteBookmark(book.id, bookmark.id) } }, Modifier.semantics { contentDescription = "Delete $name" }, enabled = enabled) { Text("Delete") }
                }
            } }
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                OutlinedTextField(title, { title = it.take(200) }, Modifier.weight(1f).focusRequester(field), label = { Text(if (renaming == null) "Title (optional)" else "New title") }, singleLine = true)
                val target = renaming
                if (target == null) Button({ val at = here; mark { api.addBookmark(book.id, at, title.trim()) } }, enabled = enabled) { Text("Add at ${clockTime(here)}") }
                else Button({ mark { api.renameBookmark(book.id, target.id, title.trim()) } }, enabled = enabled) { Text("Save") }
            }
        }
    }
    chapters(book, here, enabled && playable, play)
}

internal fun LazyListScope.chapters(book: Book, here: Long, enabled: Boolean, play: (Long?) -> Unit) {
    val chapters = book.chapters.orEmpty()
    if (chapters.isNotEmpty()) item { Text("Chapters", style = MaterialTheme.typography.titleLarge) }
    val current = book.chapterAt(here)
    itemsIndexed(chapters) { _, chapter ->
        Row(Modifier.fillMaxWidth().clickable(enabled = enabled) { play(chapter.startMs) }.padding(vertical = 8.dp)) {
            val color = if (chapter == current && here > 0) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurface
            Text(chapter.title, Modifier.weight(1f), color = color)
            Text(clockTime(chapter.startMs), color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
    }
}
