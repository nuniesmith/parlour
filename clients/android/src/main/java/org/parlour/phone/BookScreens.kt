package org.parlour.phone

import Lists
import DownloadLine
import BookPlayer
import MenuChip
import MusicPlayer
import RadioPlayer
import RAIL_LABELS
import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.*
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
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import chapterAt
import clockTime
import names
import posterPath
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.delay
import parlour.api.*
import resumePosition
import spokenLength

private val PANEL = Color(0xff171921)
private val SPEEDS = listOf(0.8, 1.0, 1.2, 1.5, 1.75, 2.0, 2.5, 3.0)
private val NAPS = listOf(15, 30, 45, 60)

/** The ways to look at an audiobooks library. [find]: what its search box looks for. */
internal enum class BookView(val label: String, val find: String? = null) {
    Shelves("Shelves"), Title("All books", "Title, author, narrator or series"), Added("Newest", Title.find), Recent("Last heard", Title.find),
    Series("Series", "Series name"), Authors("Authors", "Author name"), Lists("Playlists and collections"),
}

/** An audiobooks library: its shelves, or its books once someone looks for one. */
@Stable
internal class BookLibrary(val id: String) {
    val lists = Lists(id, "audiobooks")
    var view by mutableStateOf(BookView.Shelves)
    var shelves by mutableStateOf<Shelves?>(null)
    var books by mutableStateOf<List<Book>?>(null)
    var series by mutableStateOf<List<Series>?>(null)
    var authors by mutableStateOf<List<Author>?>(null)
    var query by mutableStateOf("")

    suspend fun load(api: Connection) {
        val asked = query.trim()
        if (view.find != null && asked.isNotEmpty()) delay(300)
        when (view) {
            BookView.Shelves -> shelves = api.phone.shelves(id)
            BookView.Series -> series = api.phone.series(id, asked)
            BookView.Authors -> authors = api.phone.authors(id, asked)
            BookView.Lists -> {} // They load themselves.
            else -> books = api.phone.books(id, asked, view.name.lowercase())
        }
    }
}

/** An open book, and its bookmarks. The player has its own copy while it plays. */
@Stable
internal class BookPage(book: Book) {
    var book by mutableStateOf(book)
    var bookmarks by mutableStateOf<List<Bookmark>>(emptyList())
    var error by mutableStateOf<String?>(null)
}

internal val Book.byline get() = authors.joinToString(", ")
private val Book.timeLeft get() = spokenLength(durationMs - (progress?.positionMs ?: 0)) + " left"
internal val Book.heardLine get() = if (progress?.finished == true) "Finished" else if (resumePosition > 0) timeLeft else spokenLength(durationMs)

@Composable
internal fun BookCover(api: Connection, book: Book, modifier: Modifier, large: Boolean = false) =
    PosterCover(api, book.id.takeIf { book.hasCover == true }, book.title, modifier, large)

/** [book]: the one whose cover to show, if any has one. */
@Composable
internal fun PosterCover(api: Connection, book: String?, title: String, modifier: Modifier, large: Boolean = false) =
    SquareCover(api, book?.let { posterPath(it, large) }, title, modifier)

/** [url]: a show's artwork, as the server names it. */
@Composable
internal fun ShowCover(api: Connection, url: String?, title: String, modifier: Modifier) =
    SquareCover(api, url?.takeIf { it.startsWith("/api/v1/") }?.removePrefix("/api/v1/"), title, modifier)

@Composable
private fun SquareCover(api: Connection, path: String?, title: String, modifier: Modifier) {
    val image = artwork(api, path)
    Box(modifier.aspectRatio(1f).clip(RoundedCornerShape(10.dp)).background(Color(0xff354f49)), Alignment.Center) {
        if (image != null) Image(image, null, Modifier.fillMaxSize(), contentScale = ContentScale.Crop)
        else Text(title.take(1).uppercase(), style = MaterialTheme.typography.headlineLarge)
    }
}

@Composable
internal fun BookTile(api: Connection, book: Book, line: String, modifier: Modifier, open: () -> Unit) = ShelfCard(modifier, open) {
    BookCover(api, book, Modifier.fillMaxWidth())
    Text(book.title, Modifier.padding(top = 6.dp), style = MaterialTheme.typography.titleSmall, maxLines = 2, overflow = TextOverflow.Ellipsis)
    Text(line, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1, overflow = TextOverflow.Ellipsis)
}

/** The shelves among [rails], in the order the profile chose. */
internal fun LazyListScope.bookShelves(api: Connection, page: Page, shelves: Shelves, rails: List<String>, open: (Book) -> Unit,
                                       openSeries: (String) -> Unit, openAuthor: (String) -> Unit) = rails.forEach { rail ->
    val title = RAIL_LABELS.getValue(rail)
    fun shelf(books: List<Book>?, line: (Book) -> String = { it.byline }) =
        tileShelf(page, title, books, Book::id, open, rail) { book, modifier, click -> BookTile(api, book, line(book), modifier, click) }
    when (rail) {
        "continue_listening" -> shelf(shelves.continueListening) { it.timeLeft }
        "continue_series" -> tileShelf(page, title, shelves.continueSeries, { it.book.id }, { open(it.book) }, rail) { next, modifier, click -> BookTile(api, next.book, next.seriesName, modifier, click) }
        "recently_added_books" -> shelf(shelves.recentlyAdded)
        "recent_series" -> tileShelf(page, title, shelves.recentSeries, Series::id, { openSeries(it.id) }, rail) { one, modifier, click -> SeriesTile(api, one, modifier, click) }
        "discover_books" -> shelf(shelves.discover)
        "listen_again" -> shelf(shelves.listenAgain)
        "newest_authors" -> tileShelf(page, title, shelves.newestAuthors, Author::id, { openAuthor(it.id) }, rail) { author, modifier, click -> AuthorTile(author, modifier, click) }
    }
}

@OptIn(ExperimentalLayoutApi::class)
internal fun LazyListScope.bookLibrary(api: Connection, page: Page, library: BookLibrary, rails: List<String>, columns: Int, open: (Book) -> Unit,
                                       openSeries: (String) -> Unit, openAuthor: (String) -> Unit, showLists: () -> Unit) {
    item(key = "books") {
        var tries by remember { mutableIntStateOf(0) }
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
                BookView.entries.forEach { view ->
                    FilterChip(library.view == view, { library.view = view }, { Text(view.label) }, Modifier.remoteFocus(page.left == null && view == library.view))
                }
            }
            library.view.find?.let { find -> OutlinedTextField(library.query, { library.query = it }, Modifier.fillMaxWidth().remoteField().remoteFocus(),
                label = { Text(find) }, singleLine = true,
                trailingIcon = if (isTv || library.query.isEmpty()) null else ({ TextButton({ library.query = "" }) { Text("Clear") } })) }
            if (failed) Retry("Could not load this list.") { tries++ }
        }
    }
    fun none(yet: String, what: String) = item { Text(if (library.query.isBlank()) yet else "No $what matches that search.") }
    when (library.view) {
        BookView.Lists -> showLists()
        BookView.Shelves -> {
            val shelves = library.shelves ?: return
            bookShelves(api, page, shelves, rails, open, openSeries, openAuthor)
            if (shelves.continueListening.isEmpty() && shelves.recentlyAdded.isEmpty() && shelves.discover.isNullOrEmpty() && shelves.listenAgain.isNullOrEmpty())
                item { Text("Nothing on the shelves yet. See All books.") }
        }
        BookView.Series -> {
            val series = library.series ?: return
            if (series.isEmpty()) none("No series yet. They come from a book's folder or its tags.", "series")
            tileGrid(page, series, columns, Series::id, { openSeries(it.id) }) { one, modifier, click -> SeriesTile(api, one, modifier, click) }
        }
        BookView.Authors -> {
            val authors = library.authors ?: return
            if (authors.isEmpty()) none("No authors yet.", "author")
            tileGrid(page, authors, columns, Author::id, { openAuthor(it.id) }) { author, modifier, click -> AuthorTile(author, modifier, click) }
        }
        else -> {
            val books = library.books ?: return
            if (books.isEmpty()) none("No books yet.", "book")
            tileGrid(page, books, columns, Book::id, open) { book, modifier, click -> BookTile(api, book, book.byline, modifier, click) }
        }
    }
}

/** Always in reach while a book is loaded. */
@Composable
internal fun MiniPlayer(api: Connection, player: BookPlayer, open: (() -> Unit)?, close: () -> Unit) {
    val episode = player.episode
    val wrong = player.error
    MiniBar({ if (episode == null) BookCover(api, player.book, Modifier.width(44.dp)) else ShowCover(api, episode.artworkUrl, episode.showTitle, Modifier.width(44.dp)) }, player.book.title,
        wrong ?: if (player.preparing) "Preparing…" else if (player.book.durationMs > 0) spokenLength(player.book.durationMs - player.position) + " left" else clockTime(player.position),
        wrong != null, if (player.playing) "Pause" else "Play", player::toggle, open, close)
}

/** Always in reach while a station is loaded. */
@Composable
internal fun MiniRadio(api: Connection, player: RadioPlayer, close: () -> Unit) = MiniBar(
    { Logo(api, player.station.logoUrl, player.station.name, Modifier.size(44.dp)) }, player.station.name,
    if (player.tuning) "Tuning…" else player.problem ?: if (!player.playing) "Stopped" else player.title?.let { "♪ $it" } ?: "Live", player.problem != null,
    if (player.playing || player.tuning) "Stop" else if (player.problem != null) "Try again" else "Play", player::toggle, null, close)

/** Always in reach while music is loaded. */
@Composable
internal fun MiniMusic(api: Connection, player: MusicPlayer, open: (() -> Unit)?, close: () -> Unit) {
    val song = player.song ?: return
    MiniBar({ PosterCover(api, song.albumId.takeIf { song.hasCover }, song.title, Modifier.width(44.dp)) }, song.title,
        player.error ?: if (player.preparing) "Preparing…" else song.artists.names, player.error != null,
        if (player.on) "Pause" else "Play", player::toggle, open, close)
}

@Composable
private fun MiniBar(picture: @Composable () -> Unit, title: String, line: String, wrong: Boolean, action: String, act: () -> Unit, open: (() -> Unit)?, close: () -> Unit) =
    Row(Modifier.fillMaxWidth().padding(vertical = 8.dp).clip(RoundedCornerShape(12.dp)).background(PANEL)
        .then(if (open == null) Modifier else Modifier.remoteFocus().clickable(onClick = open)).padding(8.dp), verticalAlignment = Alignment.CenterVertically) {
        picture()
        Column(Modifier.weight(1f).padding(horizontal = 10.dp)) {
            Text(title, style = MaterialTheme.typography.titleSmall, maxLines = 1, overflow = TextOverflow.Ellipsis)
            Text(line, style = MaterialTheme.typography.bodySmall, maxLines = if (wrong) 3 else 1, overflow = TextOverflow.Ellipsis,
                color = if (wrong) MaterialTheme.colorScheme.error else MaterialTheme.colorScheme.onSurfaceVariant)
        }
        TextButton(act, Modifier.remoteFocus()) { Text(action) }
        TextButton(close, Modifier.remoteFocus().semantics { contentDescription = "Close the player" }) { Text("✕") }
    }

@Composable
internal fun Picker(label: String, title: String, names: List<String>, chosen: Int, filters: Boolean? = null, choose: (Int) -> Unit) {
    var open by remember { mutableStateOf(false) }
    if (filters != null) MenuChip(label, filters, "$title: ${names[chosen]}", Modifier.remoteFocus()) { open = true }
    else OutlinedButton({ open = true }, Modifier.remoteFocus()) { Text(label) }
    if (open) ChoiceDialog(title, names, chosen, { open = false }) { open = false; choose(it) }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun Controls(listening: Listening, player: BookPlayer, first: Boolean) = Column(
    Modifier.fillMaxWidth().clip(RoundedCornerShape(12.dp)).background(PANEL).padding(16.dp), Arrangement.spacedBy(8.dp)) {
    val book = player.book
    val chapter = player.chapter
    val start = chapter?.startMs ?: 0
    // 0: an episode whose length nobody knows yet.
    val length = ((chapter?.endMs ?: book.durationMs) - start).coerceAtLeast(0)
    var dragged by remember { mutableStateOf<Float?>(null) }
    val shown = dragged?.toLong() ?: (player.position - start).coerceIn(0, if (length > 0) length else Long.MAX_VALUE)
    Text(chapter?.title ?: book.title, style = MaterialTheme.typography.titleMedium)
    // The remote would have to stop on a slider; its buttons skip instead.
    if (isTv) LinearProgressIndicator({ if (length > 0) shown.toFloat() / length else 0f }, Modifier.fillMaxWidth())
    else Slider(shown.toFloat(), { dragged = it }, Modifier.semantics { contentDescription = if (chapter == null) "Position" else "Position in the chapter" },
        enabled = length > 0, valueRange = 0f..length.coerceAtLeast(1).toFloat(), onValueChangeFinished = { dragged?.let { player.seek(start + it.toLong()) }; dragged = null })
    Row {
        val small = MaterialTheme.typography.bodySmall
        Text(clockTime(shown), Modifier.weight(1f), style = small)
        if (chapter != null && book.durationMs > 0) Text(spokenLength(book.durationMs - player.position) + if (player.episode == null) " left in the book" else " left in all", style = small, color = MaterialTheme.colorScheme.onSurfaceVariant)
        Text(if (length > 0) "−" + clockTime(length - shown) else "", Modifier.weight(1f), style = small, textAlign = TextAlign.End)
    }
    Row(Modifier.fillMaxWidth(), Arrangement.SpaceEvenly, Alignment.CenterVertically) {
        OutlinedButton({ player.skip(-player.back) }, Modifier.remoteFocus().semantics { contentDescription = "Back ${player.back} seconds" }) { Text("−${player.back} s") }
        Button(player::toggle, Modifier.remoteFocus(first)) { Text(if (player.preparing) "Preparing…" else if (player.playing) "Pause" else "Play") }
        OutlinedButton({ player.skip(30) }, Modifier.remoteFocus().semantics { contentDescription = "Forward 30 seconds" }) { Text("+30 s") }
    }
    if (player.away) Quiet("Parlour can't be reached. Your place is kept on this device and sent later.")
    if (player.preparing) Text("The server is converting this ${if (player.episode == null) "part of the book" else "episode"} for this device. It is kept once made.",
        style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
    FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        Picker("Speed ${player.speed}×", "Speed", SPEEDS.map { "$it×" }, SPEEDS.indexOf(player.speed)) { listening.playAt(SPEEDS[it]) }
        val left = player.sleepLeft
        val end = if (chapter == null) "At the end" else "End of chapter"
        Picker(if (player.sleepAtChapterEnd) "Sleep: ${end.lowercase()}" else if (left != null) "Sleep in ${clockTime(left)}" else "Sleep timer",
            "Sleep timer", listOf("Off") + NAPS.map { "$it minutes" } + end, if (player.sleepAtChapterEnd) NAPS.size + 1 else if (left == null) 0 else -1) {
            when (it) { 0 -> player.sleepIn(null); NAPS.size + 1 -> player.sleepAtEndOfChapter(); else -> player.sleepIn(NAPS[it - 1]) }
        }
    }
    player.error?.let { Text(it, color = MaterialTheme.colorScheme.error) }
}

/** [change] runs a request and shows its error; [play] starts from a place in
 *  the book, or where it was left. [manage] opens a page of the web UI, for admins. */
@OptIn(ExperimentalLayoutApi::class)
internal fun LazyListScope.book(api: Connection, page: Page, open: BookPage, listening: Listening, enabled: Boolean, openSeries: (String) -> Unit, openAuthor: (String) -> Unit,
                                play: (Long?) -> Unit, manage: ((String) -> Unit)?, change: (suspend () -> Unit) -> Unit) {
    val player = listening.player?.takeIf { it.book.id == open.book.id }
    val book = player?.book ?: open.book
    item { Row(horizontalArrangement = Arrangement.spacedBy(GAP)) {
        BookCover(api, book, Modifier.width(130.dp), large = true)
        Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
            Text(book.title, style = MaterialTheme.typography.headlineSmall)
            book.subtitle?.let { Text(it, color = MaterialTheme.colorScheme.onSurfaceVariant) }
            book.authorRefs.orEmpty().forEach { NameLink(page, it.id, it.name, openAuthor) }
            book.series.orEmpty().forEach { NameLink(page, it.id, listOfNotNull(it.sequence?.let { place -> "Book $place of" }, it.name).joinToString(" "), openSeries) }
            listOfNotNull(
                book.narrators.orEmpty().joinToString(", ").takeIf { it.isNotEmpty() }?.let { "Read by $it" },
                listOfNotNull(book.year?.toString(), spokenLength(book.durationMs)).joinToString(" · "),
                "Finished".takeIf { book.progress?.finished == true },
            ).forEach { Text(it, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant) }
        }
    } }
    val playable = book.available != false && !book.tracks.isNullOrEmpty()
    // Only once: scrolling back up shouldn't pull the remote here.
    val first = page.left == null
    if (!playable) item { Text("This book's files are not available right now.", color = MaterialTheme.colorScheme.error) }
    else item(key = "player") {
        if (player != null) Controls(listening, player, first)
        else Button({ page.left = null; play(null) }, Modifier.fillMaxWidth().remoteFocus(first), enabled = enabled) {
            Text(if (book.resumePosition > 0) "Resume at ${clockTime(book.resumePosition)}" else "Play")
        }
        LaunchedEffect(player == null) { page.left = "player" }
    }
    item(key = "manage") {
        fun progress(restart: Boolean = false, write: suspend () -> BookProgress) = change {
            val changed = book.copy(progress = write())
            open.book = changed
            player?.changed(changed, restart)
        }
        val finished = book.progress?.finished == true
        val hidden = book.progress?.hidden == true
        val started = (player?.position ?: book.resumePosition) > 0
        if (playable) api.keep?.let { DownloadLine(it, book.id, false, book.title, book.byline, listening::remove) }
        FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            @Composable fun Act(name: String, act: () -> Unit) = OutlinedButton(act, Modifier.remoteFocus(), enabled = enabled) { Text(name) }
            // Un-finishing puts the place back to the start, as on the web.
            Act(if (finished) "Mark as not finished" else "Mark as finished") { progress(finished) { api.phone.progress(book.id, finished = !finished) } }
            if (started || finished) Act("Start over") { progress(true) { api.phone.startOver(book.id); BookProgress(positionMs = 0, finished = false) } }
            if (started && !finished) Act(if (hidden) "Show in Continue listening" else "Hide from Continue listening") { progress { api.phone.progress(book.id, hidden = !hidden) } }
            AddToPlaylist(api, book.libraryId, book = book.id)
            manage?.let { Act("Add to collection") { it("/book/${book.id}") } }
        }
    }
    book.overview?.let { item { Text(it, Modifier.remoteStop()) } }
    item(key = "bookmarks") { Bookmarks(api, open, player, book, enabled, playable, play, change) }
    chapters(book, enabled && playable, { player?.position ?: book.resumePosition }, play)
}

internal fun LazyListScope.chapters(book: Book, enabled: Boolean, place: () -> Long, play: (Long?) -> Unit) {
    val chapters = book.chapters.orEmpty()
    if (chapters.isNotEmpty()) item { Text("Chapters", style = MaterialTheme.typography.titleLarge) }
    items(chapters) { chapter ->
        val here = place()
        Row(Modifier.fillMaxWidth().remoteFocus().clickable(enabled = enabled) { play(chapter.startMs) }.padding(8.dp)) {
            val current = here > 0 && chapter == book.chapterAt(here)
            Text(chapter.title, Modifier.weight(1f), color = if (current) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurface)
            Text(clockTime(chapter.startMs), color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
    }
}

@Composable
private fun Bookmarks(api: Connection, open: BookPage, player: BookPlayer?, book: Book, enabled: Boolean, playable: Boolean,
                      play: (Long?) -> Unit, change: (suspend () -> Unit) -> Unit) = Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
    LaunchedEffect(open) {
        try { open.bookmarks = api.phone.bookmarks(book.id) }
        catch (e: CancellationException) { throw e }
        catch (_: Exception) { open.error = "Could not load the bookmarks." }
    }
    var title by remember { mutableStateOf("") }
    var renaming by remember { mutableStateOf<Bookmark?>(null) }
    val field = remember { FocusRequester() }
    fun mark(write: suspend () -> Unit) = change { write(); open.bookmarks = api.phone.bookmarks(book.id); open.error = null; title = ""; renaming = null }
    Text("Bookmarks", style = MaterialTheme.typography.titleLarge)
    open.error?.let { Text(it, color = MaterialTheme.colorScheme.error) }
    open.bookmarks.forEach { bookmark -> key(bookmark.id) {
        val name = bookmark.title.ifEmpty { "Bookmark" }
        Row(verticalAlignment = Alignment.CenterVertically) {
            TextButton({ play(bookmark.positionMs) }, Modifier.weight(1f).remoteFocus(), enabled = enabled && playable) {
                Text("${clockTime(bookmark.positionMs)}  $name", Modifier.fillMaxWidth(), maxLines = 2)
            }
            TextButton({ renaming = bookmark; title = bookmark.title; field.requestFocus() }, Modifier.remoteFocus().semantics { contentDescription = "Rename $name" }, enabled = enabled) { Text("Rename") }
            TextButton({ mark { api.phone.deleteBookmark(book.id, bookmark.id) } }, Modifier.remoteFocus().semantics { contentDescription = "Delete $name" }, enabled = enabled) { Text("Delete") }
        }
    } }
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        OutlinedTextField(title, { title = it.take(200) }, Modifier.weight(1f).focusRequester(field).remoteField().remoteFocus(),
            label = { Text(if (renaming == null) "Title (optional)" else "New title") }, singleLine = true)
        val target = renaming
        val here = player?.position ?: book.resumePosition
        if (target == null) Button({ mark { api.phone.addBookmark(book.id, here, title.trim()) } }, Modifier.remoteFocus(), enabled = enabled) { Text("Add at ${clockTime(here)}") }
        else Button({ mark { api.phone.renameBookmark(book.id, target.id, title.trim()) } }, Modifier.remoteFocus(), enabled = enabled) { Text("Save") }
    }
}
