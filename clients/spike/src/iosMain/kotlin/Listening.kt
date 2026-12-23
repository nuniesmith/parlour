import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.LazyRow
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
private fun saveSpeed(book: String, speed: Double) = NSUserDefaults.standardUserDefaults.setDouble(speed, "speed.$book")

/** An audiobooks library: its shelves, or its books once someone looks for one. */
internal class BookLibrary(private val id: String) {
    val lists = Lists(id, books = true)
    var listing by mutableStateOf(false)
    var shelves by mutableStateOf<Shelves?>(null)
    var books by mutableStateOf<List<Book>?>(null)
    var all by mutableStateOf(false)
    var query by mutableStateOf("")
    var sort by mutableStateOf("title")

    suspend fun load(api: Phone) {
        if (!all) { shelves = api.shelves(id); return }
        val asked = query.trim()
        if (asked.isNotEmpty()) delay(300)
        books = api.books(id, asked, sort)
    }
}

/** An open book, and its bookmarks. The player has its own copy while it plays. */
internal class BookPage(book: Book) {
    var book by mutableStateOf(book)
    var bookmarks by mutableStateOf<List<Bookmark>>(emptyList())
    var error by mutableStateOf<String?>(null)
}

@Composable
internal fun BookCover(api: Phone, book: Book, modifier: Modifier) =
    SquareCover(artwork("poster", book.id.takeIf { book.hasCover == true }, load = api::poster), book.title, modifier)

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
            maxLines = 1, overflow = TextOverflow.Ellipsis)
    }

internal fun LazyListScope.bookShelf(api: Phone, title: String, books: List<Pair<Book, String>>, enabled: Boolean, open: (Book) -> Unit) {
    if (books.isEmpty()) return
    item { Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
        Text(title, style = MaterialTheme.typography.titleLarge)
        LazyRow(horizontalArrangement = Arrangement.spacedBy(GAP)) {
            items(books) { (book, line) -> key(book.id) { BookTile(api, book, line, enabled, Modifier.width(132.dp), open) } }
        }
    } }
}

internal val Book.byline get() = authors.joinToString(", ")

/** The shelves in the web's order; Home shows only the first two. */
internal fun LazyListScope.bookShelves(api: Phone, shelves: Shelves, home: Boolean, enabled: Boolean, open: (Book) -> Unit) {
    bookShelf(api, "Continue listening", shelves.continueListening.map { it to it.timeLeft }, enabled, open)
    bookShelf(api, "Continue series", shelves.continueSeries.orEmpty().map { it.book to it.seriesName }, enabled, open)
    if (home) return
    bookShelf(api, "Recently added", shelves.recentlyAdded.map { it to it.byline }, enabled, open)
    bookShelf(api, "Discover", shelves.discover.orEmpty().map { it to it.byline }, enabled, open)
    bookShelf(api, "Listen again", shelves.listenAgain.orEmpty().map { it to it.byline }, enabled, open)
}

internal fun LazyListScope.bookLibrary(api: Phone, library: BookLibrary, columns: Int, enabled: Boolean, open: (Book) -> Unit,
                                       showLists: () -> Unit) {
    item(key = "books") {
        var tries by remember { mutableStateOf(0) }
        var failed by remember { mutableStateOf(false) }
        // Runs again on coming back, so the shelves follow what was heard.
        LaunchedEffect(library.all, library.query, library.sort, tries) {
            failed = false
            try { library.load(api) }
            catch (e: CancellationException) { throw e }
            catch (_: Exception) { failed = true }
        }
        Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
            // Wraps: scrolled sideways, the last chip is out of sight on a phone.
            FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                FilterChip(!library.all && !library.listing, { library.all = false; library.listing = false }, { Text("Shelves") })
                listOf("title" to "All books", "added" to "Newest", "recent" to "Last heard").forEach { (sort, label) ->
                    FilterChip(library.all && !library.listing && library.sort == sort, { library.sort = sort; library.all = true; library.listing = false }, { Text(label) })
                }
                FilterChip(library.listing, { library.listing = true }, { Text("Playlists and collections") })
            }
            if (library.all && !library.listing) OutlinedTextField(library.query, { library.query = it }, Modifier.fillMaxWidth(),
                label = { Text("Title, author, narrator or series") }, singleLine = true,
                trailingIcon = { if (library.query.isNotEmpty()) TextButton({ library.query = "" }) { Text("Clear") } })
            if (failed) Retry("Could not load the books.") { tries++ }
        }
    }
    if (library.listing) return showLists()
    if (!library.all) {
        val shelves = library.shelves ?: return
        bookShelves(api, shelves, false, enabled, open)
        if (shelves.continueListening.isEmpty() && shelves.recentlyAdded.isEmpty() && shelves.discover.isNullOrEmpty() && shelves.listenAgain.isNullOrEmpty())
            item { Text("Nothing on the shelves yet. See All books.") }
        return
    }
    val books = library.books ?: return
    if (books.isEmpty()) item { Text(if (library.query.isBlank()) "No books yet." else "No book matches that search.") }
    bookGrid(api, books, columns, enabled, open)
}

internal fun LazyListScope.bookGrid(api: Phone, books: List<Book>, columns: Int, enabled: Boolean, open: (Book) -> Unit) =
    items(books.chunked(columns)) { row ->
        Row(horizontalArrangement = Arrangement.spacedBy(GAP)) {
            row.forEach { book -> key(book.id) { BookTile(api, book, book.byline, enabled, Modifier.weight(1f), open) } }
            repeat(columns - row.size) { Spacer(Modifier.weight(1f)) }
        }
    }

/** Always in reach while a book is loaded. */
@Composable
internal fun MiniPlayer(api: Phone, player: BookPlayer, open: () -> Unit, close: () -> Unit) {
    Row(Modifier.fillMaxWidth().padding(vertical = 8.dp).clip(RoundedCornerShape(12.dp)).background(Color(0xff171921))
        .clickable(onClick = open).padding(8.dp), verticalAlignment = Alignment.CenterVertically) {
        val episode = player.episode
        if (episode == null) BookCover(api, player.book, Modifier.width(44.dp))
        else ShowCover(api, episode.artworkUrl, episode.showTitle, Modifier.width(44.dp))
        Column(Modifier.weight(1f).padding(horizontal = 10.dp)) {
            Text(player.book.title, style = MaterialTheme.typography.titleSmall, maxLines = 1, overflow = TextOverflow.Ellipsis)
            Text(if (player.preparing) "Preparing…" else if (player.book.durationMs > 0) spokenLength(player.book.durationMs - player.position) + " left" else clockTime(player.position),
                style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
        TextButton(player::toggle) { Text(if (player.playing) "Pause" else "Play") }
        TextButton(close, Modifier.semantics { contentDescription = "Close the player" }) { Text("✕") }
    }
}

@Composable
internal fun Picker(label: String, choices: List<Pair<String, () -> Unit>>, spoken: String = label, enabled: Boolean = true) {
    var open by remember { mutableStateOf(false) }
    Box {
        OutlinedButton({ open = true }, Modifier.semantics { contentDescription = spoken }, enabled = enabled) { Text(label) }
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
 *  place in the book, or where it was left. */
internal fun LazyListScope.book(api: Phone, page: BookPage, player: BookPlayer?, enabled: Boolean,
                                play: (Long?) -> Unit, change: (suspend () -> Unit) -> Unit) {
    val book = player?.book ?: page.book
    val here = player?.position ?: book.resumePosition
    item { Row(horizontalArrangement = Arrangement.spacedBy(GAP)) {
        BookCover(api, book, Modifier.width(130.dp))
        Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
            Text(book.title, style = MaterialTheme.typography.headlineSmall)
            book.subtitle?.let { Text(it, color = MaterialTheme.colorScheme.onSurfaceVariant) }
            if (book.authors.isNotEmpty()) Text(book.byline, color = MaterialTheme.colorScheme.primary)
            listOfNotNull(
                book.series.orEmpty().joinToString(" · ") { series -> listOfNotNull(series.sequence?.let { "Book $it of" }, series.name).joinToString(" ") },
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
    item(key = "manage") {
        fun manage(restart: Boolean = false, write: suspend () -> BookProgress) = change {
            val changed = book.copy(progress = write())
            page.book = changed
            player?.changed(changed, restart)
        }
        val finished = book.progress?.finished == true
        val hidden = book.progress?.hidden == true
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            Picker("More", listOfNotNull(
                // Un-finishing puts the place back to the start, as on the web.
                (if (finished) "Mark as not finished" else "Mark as finished") to { manage(finished) { api.progress(book.id, finished = !finished) } },
                "Start over" to { manage(true) { api.startOver(book.id); BookProgress(positionMs = 0, finished = false) } },
                if (finished || here == 0L) null else (if (hidden) "Show in Continue listening" else "Hide from Continue listening") to { manage { api.progress(book.id, hidden = !hidden) } },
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
