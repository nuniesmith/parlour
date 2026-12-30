import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.launch
import parlour.api.*

private val GAP = 14.dp

internal class PlaylistPage(playlist: Playlist) { var playlist by mutableStateOf(playlist) }
internal class CollectionPage(collection: BookCollection) { var collection by mutableStateOf(collection) }

/** Runs again when its page comes back, keeping what was there if it fails. */
@Composable
internal fun Refresh(page: Any, load: suspend () -> Unit) = LaunchedEffect(page) {
    try { load() }
    catch (e: CancellationException) { throw e }
    catch (_: Exception) { /* What was loaded before still stands. */ }
}

@Composable
private fun ListTile(api: Phone, name: String, line: String, covers: List<String>, enabled: Boolean, open: () -> Unit) =
    Column(Modifier.width(POSTER).clickable(enabled = enabled, onClick = open)) {
        if (covers.size < 4) ShowCover(api, covers.firstOrNull(), name, Modifier.fillMaxWidth())
        else covers.take(4).chunked(2).forEach { pair -> Row { pair.forEach { ShowCover(api, it, name, Modifier.weight(1f).padding(1.dp)) } } }
        Named(name, line)
    }

/** [change] runs a request and shows its error. [manage]: for admins. */
internal fun LazyListScope.lists(api: Phone, lists: Lists, enabled: Boolean, openPlaylist: (String) -> Unit, openCollection: (String) -> Unit,
                                 manage: WebAdmin? = null, change: (suspend () -> Unit) -> Unit) {
    item(key = "lists") {
        var tries by remember { mutableStateOf(0) }
        var failed by remember { mutableStateOf(false) }
        var naming by remember { mutableStateOf(false) }
        LaunchedEffect(lists, tries, manage?.visits) {
            failed = false
            try { lists.load(api) }
            catch (e: CancellationException) { throw e }
            catch (_: Exception) { failed = true }
        }
        if (naming) NameDialog("New playlist", "Create", "", null, { naming = false }) { name, _ -> change {
            api.createPlaylist(lists.library, name)
            lists.playlists = api.playlists(lists.library)
        } }
        Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text(if (lists.books) "Your playlists" else "Playlists", Modifier.weight(1f), style = MaterialTheme.typography.titleLarge)
                TextButton({ naming = true }, enabled = enabled) { Text("New playlist") }
            }
            if (failed) Retry("Could not load the playlists.") { tries++ }
            val playlists = lists.playlists
            if (playlists?.isEmpty() == true) Text("None yet. Make one here, or from ${oneHeld(lists.kind)}. Only this profile sees them.",
                style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
            if (!playlists.isNullOrEmpty()) TileRow {
                items(playlists, key = { it.id }) { ListTile(api, it.name, it.counts, it.covers, enabled) { openPlaylist(it.id) } }
            }
        }
    }
    if (lists.books && lists.playlists != null) item(key = "collections") { Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Text("Collections", style = MaterialTheme.typography.titleLarge)
        if (lists.collections.isEmpty()) Text(if (manage == null) "None yet. Admins make them, for everyone with this library." else "None yet. Everyone with this library sees the ones you make.",
            style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
        else TileRow {
            items(lists.collections, key = { it.id }) { ListTile(api, it.name, bookCount(it.bookCount), it.covers, enabled) { openCollection(it.id) } }
        }
        manage?.let { SideButton({ it.open("library/${lists.library}?view=collections") }, enabled = enabled) { Text("New collection") } }
    } }
}

/** Asks for a name, and with [description] for that too. */
@Composable
private fun NameDialog(title: String, action: String, name: String, description: String?, close: () -> Unit, save: (String, String) -> Unit) {
    var typed by remember { mutableStateOf(name) }
    var about by remember { mutableStateOf(description.orEmpty()) }
    AlertDialog(close, { TextButton({ close(); save(typed.trim(), about.trim()) }, enabled = typed.isNotBlank()) { Text(action) } },
        dismissButton = { TextButton(close) { Text("Cancel") } }, title = { Text(title) }, text = { Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
            OutlinedTextField(typed, { typed = it.take(200) }, Modifier.fillMaxWidth(), label = { Text("Playlist name") }, singleLine = true)
            if (description != null) OutlinedTextField(about, { about = it.take(4000) }, Modifier.fillMaxWidth(), label = { Text("Description") }, maxLines = 4)
        } })
}

@OptIn(ExperimentalLayoutApi::class)
internal fun LazyListScope.playlist(api: Phone, page: PlaylistPage, enabled: Boolean, openBook: (String) -> Unit, openEpisode: (String) -> Unit, open: (Video) -> Unit,
                                    watch: (Video, List<Video>) -> Unit, acts: MusicActs?, gone: () -> Unit, change: (suspend () -> Unit) -> Unit) {
    val playlist = page.playlist
    val entries = playlist.items.orEmpty()
    val songs = entries.mapNotNull { it.track }
    val videos = entries.mapNotNull { it.video }
    // After a failure too: it may have changed somewhere else.
    fun edit(write: suspend () -> Unit) = change { try { write() } finally { page.playlist = api.playlist(playlist.id) } }
    item(key = "playlist") {
        Refresh(page) { page.playlist = api.playlist(playlist.id) }
        var renaming by remember { mutableStateOf(false) }
        var deleting by remember { mutableStateOf(false) }
        if (renaming) NameDialog("Rename playlist", "Save", playlist.name, playlist.description.orEmpty(), { renaming = false }) { name, about ->
            edit { api.renamePlaylist(playlist.id, name, about) }
        }
        if (deleting) Sure("Delete “${playlist.name}”?", "Its ${held(playlist.libraryKind)}s stay in the library.", "Delete", { deleting = false }) {
            change { api.deletePlaylist(playlist.id); gone() }
        }
        Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
            Text(playlist.name, style = MaterialTheme.typography.headlineMedium)
            playlist.description?.let { Text(it) }
            Text(playlist.counts, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
            FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                if (acts != null && songs.isNotEmpty()) {
                    Button({ acts.play(songs, 0, false) }, enabled = enabled) { Text("Play") }
                    SideButton({ acts.play(songs, null, true) }, enabled = enabled) { Text("Shuffle") }
                }
                videos.toPlay?.let { Button({ watch(it, videos) }, enabled = enabled) { Text("Play") } }
                SideButton({ renaming = true }, enabled = enabled) { Text("Rename") }
                SideButton({ deleting = true }, enabled = enabled, danger = true) { Text("Delete") }
            }
        }
    }
    if (entries.isEmpty()) item { Text("Nothing here yet. Use Add to playlist on ${oneHeld(playlist.libraryKind)}.") }
    itemsIndexed(entries, key = { _, entry -> entry.id }) { index, entry ->
        val book = entry.book
        val episode = entry.episode
        val song = entry.track
        val video = entry.video
        val title = book?.title ?: episode?.title ?: song?.title ?: video?.title.orEmpty()
        var removing by remember { mutableStateOf(false) }
        fun remove() = change {
            if (api.removeFromPlaylist(playlist.id, entry.id)) gone() else page.playlist = api.playlist(playlist.id)
        }
        if (removing) Sure("Remove the last one?", "The playlist goes with it.", "Remove", { removing = false }, ::remove)
        val changes = listOfNotNull(
            if (video != null) "Play from here" to { watch(video, videos) } else null,
            if (index > 0) "Move up" to { edit { api.orderPlaylist(playlist.id, entries.moved(index, -1)) } } else null,
            if (index < entries.lastIndex) "Move down" to { edit { api.orderPlaylist(playlist.id, entries.moved(index, 1)) } } else null,
            "Remove from playlist" to { if (entries.size == 1) removing = true else remove() },
        )
        if (song != null && acts != null) SongLine(acts, songs, songs.indexOf(song), enabled, changes = changes)
        else Row(Modifier.ruled(), verticalAlignment = Alignment.CenterVertically) {
            Row(Modifier.weight(1f).clickable(enabled = enabled) { if (book != null) openBook(book.id) else if (video != null) open(video) else episode?.let { openEpisode(it.id) } },
                horizontalArrangement = Arrangement.spacedBy(10.dp), verticalAlignment = Alignment.CenterVertically) {
                if (book != null) BookCover(api, book, Modifier.width(52.dp)) else if (video != null) Still(video) { WidePicture(api, video, it) } else ShowCover(api, episode?.artworkUrl, episode?.showTitle.orEmpty(), Modifier.width(52.dp))
                Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
                    Text(title, maxLines = 2, overflow = TextOverflow.Ellipsis)
                    Text(book?.let { listOf(it.byline, it.heardLine).filter { part -> part.isNotEmpty() }.joinToString(" · ") }
                        ?: video?.entryLine ?: episode?.let { "${it.showTitle} · ${it.facts}" }.orEmpty(), style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 2, overflow = TextOverflow.Ellipsis)
                }
            }
            More(title, changes, enabled = enabled)
        }
    }
}

@Composable
private fun Sure(title: String, text: String, action: String, close: () -> Unit, act: () -> Unit) = AlertDialog(close,
    { TextButton({ close(); act() }) { Text(action) } }, dismissButton = { TextButton(close) { Text("Cancel") } }, title = { Text(title) }, text = { Text(text) })

/** [manage]: for admins. [gone]: the collection was deleted. */
internal fun LazyListScope.collection(api: Phone, page: CollectionPage, columns: Int, enabled: Boolean, manage: WebAdmin?, gone: () -> Unit, open: (Book) -> Unit) {
    val collection = page.collection
    item(key = "collection") {
        Refresh(page to manage?.visits) { try { page.collection = api.collection(collection.id) } catch (_: Gone) { gone() } }
        Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
            Text(collection.name, style = MaterialTheme.typography.headlineMedium)
            collection.description?.let { Text(it) }
            Text(bookCount(collection.bookCount) + " · shared with everyone who has this library", style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant)
            manage?.let { SideButton({ it.open("collection/${collection.id}") }, enabled = enabled) { Text("Edit collection") } }
        }
    }
    if (collection.books.isNullOrEmpty()) item { Text("No books in it yet.") }
    bookGrid(api, collection.books.orEmpty(), columns, enabled, open)
}

@Composable
internal fun AddToPlaylist(api: Phone, library: String?, book: String? = null, episode: String? = null, album: String? = null, enabled: Boolean) {
    if (library == null) return
    var open by remember { mutableStateOf(false) }
    SideButton({ open = true }, enabled = enabled) { Text("Add to playlist") }
    if (open) AddDialog(api, library, book, episode, album) { open = false }
}

/** Puts something in one of the profile's playlists that take it, or a new one. [all]: what it adds
 *  several of, as an album does its songs. */
@Composable
internal fun AddDialog(api: Phone, library: String, item: String? = null, episode: String? = null, album: String? = null, all: String? = "songs".takeIf { album != null }, close: () -> Unit) {
    val scope = rememberCoroutineScope()
    var playlists by remember { mutableStateOf<List<Playlist>?>(null) }
    /** Where it went from here: the server doesn't mark the playlists that hold all of something. */
    var added by remember { mutableStateOf(emptySet<String>()) }
    var name by remember { mutableStateOf("") }
    var busy by remember { mutableStateOf(true) }
    var error by remember { mutableStateOf<String?>(null) }
    // The dialog covers the page, so it shows its own errors.
    suspend fun attempt(message: String, block: suspend () -> Unit) {
        busy = true; error = null
        try { block() }
        catch (e: CancellationException) { throw e }
        catch (_: Exception) { error = message }
        finally { busy = false }
    }
    suspend fun load() { playlists = api.playlists(library, item, episode) }
    suspend fun add(to: String) = try { api.addToPlaylist(to, item, episode, album); added += to } finally { load() }
    LaunchedEffect(Unit) { attempt("Could not load your playlists.") { load() } }
    AlertDialog(close, { TextButton(close) { Text("Done") } }, title = { Text("Add to playlist") }, text = {
        Column(Modifier.verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(6.dp)) {
            if (playlists?.isEmpty() == true) Text("No playlists to add it to yet.")
            playlists.orEmpty().forEach { playlist -> key(playlist.id) {
                val has = playlist.contains == true || playlist.id in added
                TextButton({ scope.launch { attempt("Could not add it." + all?.let { " Its $it may all be in there already." }.orEmpty()) { add(playlist.id) } } },
                    Modifier.fillMaxWidth(), enabled = !busy && !has) {
                    Text((if (has) "✓ " else "") + playlist.name, Modifier.weight(1f), maxLines = 2, overflow = TextOverflow.Ellipsis)
                    Text(playlist.itemCount.toString())
                }
            } }
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                OutlinedTextField(name, { name = it.take(200) }, Modifier.weight(1f), label = { Text("New playlist") }, singleLine = true)
                TextButton({ scope.launch { attempt("Could not make the playlist.") {
                    val made = api.createPlaylist(library, name.trim())
                    name = ""
                    add(made.id)
                } } }, enabled = !busy && name.isNotBlank()) { Text("Create") }
            }
            error?.let { Text(it, color = MaterialTheme.colorScheme.error) }
        }
    })
}
