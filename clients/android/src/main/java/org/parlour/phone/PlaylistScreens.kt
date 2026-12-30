package org.parlour.phone

import Gone
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import Lists
import More
import Named
import SideButton
import Still
import bookCount
import byline
import counts
import entryLine
import facts
import heardLine
import held
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.launch
import lines
import moved
import oneHeld
import ruled
import toPlay
import parlour.api.*

@Stable
internal class PlaylistPage(playlist: Playlist) {
    var playlist by mutableStateOf(playlist)
    /** The entry the remote moves to, because the one it was on is going. */
    var next by mutableStateOf<String?>(null)
}

@Stable
internal class CollectionPage(collection: BookCollection) { var collection by mutableStateOf(collection) }

/** Runs again when its page comes back, keeping what was there if it fails. */
@Composable
internal fun Refresh(page: Any, load: suspend () -> Unit) = LaunchedEffect(page) {
    try { load() }
    catch (e: CancellationException) { throw e }
    catch (_: Exception) { /* What was loaded before still stands. */ }
}

@Composable
private fun ListTile(api: Connection, name: String, line: String, covers: List<String>, modifier: Modifier, open: () -> Unit) = ShelfCard(modifier, open) {
    if (covers.size < 4) ShowCover(api, covers.firstOrNull(), name, Modifier.fillMaxWidth())
    else covers.take(4).chunked(2).forEach { pair -> Row { pair.forEach { ShowCover(api, it, name, Modifier.weight(1f).padding(1.dp)) } } }
    Named(name, line)
}

/** [change] runs a request and shows its error. [manage] opens a page of the web UI, for admins. */
internal fun LazyListScope.lists(api: Connection, page: Page, lists: Lists, openPlaylist: (String) -> Unit, openCollection: (String) -> Unit,
                                 manage: ((String) -> Unit)? = null, change: (suspend () -> Unit) -> Unit) {
    val title = if (lists.books) "Your playlists" else "Playlists"
    item(key = "lists") {
        var tries by remember { mutableIntStateOf(0) }
        var failed by remember { mutableStateOf(false) }
        var naming by remember { mutableStateOf(false) }
        LaunchedEffect(lists, tries) {
            failed = false
            try { lists.load(api.phone) }
            catch (e: CancellationException) { throw e }
            catch (_: Exception) { failed = true }
        }
        if (naming) NameDialog("New playlist", "Create", "", null, { naming = false }) { name, _ -> change {
            api.phone.createPlaylist(lists.library, name)
            lists.playlists = api.phone.playlists(lists.library)
        } }
        Column {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text(title, Modifier.weight(1f), style = MaterialTheme.typography.titleLarge)
                TextButton({ naming = true }, Modifier.remoteFocus()) { Text("New playlist") }
            }
            if (failed) Retry("Could not load the playlists.") { tries++ }
            if (lists.playlists?.isEmpty() == true) Quiet("None yet. Make one here, or from ${oneHeld(lists.kind)}. Only this profile sees them.")
        }
    }
    tileShelf(page, title, lists.playlists, Playlist::id, { openPlaylist(it.id) }, titled = false) { list, modifier, click ->
        ListTile(api, list.name, list.counts, list.covers, modifier, click)
    }
    if (!lists.books || lists.playlists == null) return
    if (lists.collections.isEmpty()) item(key = "collections") { Column {
        Text("Collections", style = MaterialTheme.typography.titleLarge)
        Quiet(if (manage == null) "None yet. Admins make them, for everyone with this library." else "None yet. Everyone with this library sees the ones you make.")
    } }
    tileShelf(page, "Collections", lists.collections, BookCollection::id, { openCollection(it.id) }) { collection, modifier, click ->
        ListTile(api, collection.name, bookCount(collection.bookCount), collection.covers, modifier, click)
    }
    manage?.let { item(key = "manage-collections") { SideButton({ it("/library/${lists.library}?view=collections") }) { Text("New collection") } } }
}

/** Asks for a name, and with [description] for that too. */
@Composable
private fun NameDialog(title: String, action: String, name: String, description: String?, close: () -> Unit, save: (String, String) -> Unit) {
    var typed by remember { mutableStateOf(name) }
    var about by remember { mutableStateOf(description.orEmpty()) }
    AlertDialog(close, { TextButton({ close(); save(typed.trim(), about.trim()) }, Modifier.remoteFocus(), enabled = typed.isNotBlank()) { Text(action) } },
        dismissButton = { TextButton(close, Modifier.remoteFocus()) { Text("Cancel") } }, title = { Text(title) }, text = { Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
            OutlinedTextField(typed, { typed = it.take(200) }, Modifier.fillMaxWidth().remoteField().remoteFocus(true), label = { Text("Playlist name") }, singleLine = true)
            if (description != null) OutlinedTextField(about, { about = it.take(4000) }, Modifier.fillMaxWidth().remoteField().remoteFocus(), label = { Text("Description") }, maxLines = 4)
        } })
}

@Composable
private fun Sure(title: String, text: String, action: String, close: () -> Unit, act: () -> Unit) = AlertDialog(close,
    { TextButton({ close(); act() }, Modifier.remoteFocus()) { Text(action) } },
    dismissButton = { TextButton(close, Modifier.remoteFocus(true)) { Text("Cancel") } }, title = { Text(title) }, text = { Text(text) })

/** A row's ⋯ button; on a TV its menu is a dialog, which a remote walks more easily. [here]: the remote moves to it. */
@Composable
internal fun RowMenu(of: String, acts: List<Pair<String, () -> Unit>>, here: Boolean = false, enabled: Boolean = true) =
    More(of, acts, Modifier.remoteFocus(here), enabled, instead = if (isTv) ({ close -> Menu(of, acts, close) }) else null)

@Composable
private fun Menu(title: String, acts: List<Pair<String, () -> Unit>>, close: () -> Unit) = AlertDialog(close,
    { TextButton(close, Modifier.remoteFocus()) { Text("Close") } }, title = { Text(title, maxLines = 2, overflow = TextOverflow.Ellipsis) }, text = { Column {
        acts.forEachIndexed { i, (name, act) ->
            TextButton({ close(); act() }, Modifier.fillMaxWidth().remoteFocus(i == 0)) { Text(name, Modifier.fillMaxWidth()) }
        }
    } })

@OptIn(ExperimentalLayoutApi::class)
internal fun LazyListScope.playlist(api: Connection, page: Page, open: PlaylistPage, openBook: (String) -> Unit, openEpisode: (String) -> Unit, openVideo: (Video) -> Unit,
                                    watch: (Video, List<Video>) -> Unit, acts: MusicActs?, gone: () -> Unit, change: (suspend () -> Unit) -> Unit) {
    val playlist = open.playlist
    val entries = playlist.items.orEmpty()
    val songs = entries.mapNotNull { it.track }
    val videos = entries.mapNotNull { it.video }
    // After a failure too: it may have changed somewhere else.
    fun edit(write: suspend () -> Unit) = change { try { write() } finally { open.playlist = api.phone.playlist(playlist.id) } }
    item(key = "playlist") {
        Refresh(open) { open.playlist = api.phone.playlist(playlist.id) }
        var renaming by remember { mutableStateOf(false) }
        var deleting by remember { mutableStateOf(false) }
        if (renaming) NameDialog("Rename playlist", "Save", playlist.name, playlist.description.orEmpty(), { renaming = false }) { name, about ->
            edit { api.phone.renamePlaylist(playlist.id, name, about) }
        }
        if (deleting) Sure("Delete “${playlist.name}”?", "Its ${held(playlist.libraryKind)}s stay in the library.", "Delete", { deleting = false }) {
            change { api.phone.deletePlaylist(playlist.id); gone() }
        }
        Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
            Text(playlist.name, style = MaterialTheme.typography.headlineSmall)
            playlist.description?.let { Text(it, Modifier.remoteStop()) }
            Quiet(playlist.counts)
            FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                if (acts != null && songs.isNotEmpty()) {
                    Button({ acts.play(songs, 0, false) }, Modifier.remoteFocus(startHere(page))) { Text("Play") }
                    SideButton({ acts.play(songs, null, true) }, Modifier.remoteFocus()) { Text("Shuffle") }
                }
                // The remote comes back to it from the player.
                videos.toPlay?.let { Button({ page.left = null; watch(it, videos) }, Modifier.remoteFocus(startHere(page))) { Text("Play") } }
                SideButton({ renaming = true }, Modifier.remoteFocus(page.left == null && songs.isEmpty() && videos.isEmpty())) { Text("Rename") }
                SideButton({ deleting = true }, Modifier.remoteFocus(), danger = true) { Text("Delete") }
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
        fun remove() {
            open.next = (entries.getOrNull(index + 1) ?: entries.getOrNull(index - 1))?.id
            change { if (api.phone.removeFromPlaylist(playlist.id, entry.id)) gone() else open.playlist = api.phone.playlist(playlist.id) }
        }
        if (removing) Sure("Remove the last one?", "The playlist goes with it.", "Remove", { removing = false }, ::remove)
        val changes = listOfNotNull(
            if (video != null) "Play from here" to { page.left = entry.id; watch(video, videos) } else null,
            if (index > 0) "Move up" to { edit { api.phone.orderPlaylist(playlist.id, entries.moved(index, -1)) } } else null,
            if (index < entries.lastIndex) "Move down" to { edit { api.phone.orderPlaylist(playlist.id, entries.moved(index, 1)) } } else null,
            "Remove from playlist" to { if (entries.size == 1) removing = true else remove() },
        )
        // Once, so moving entries doesn't pull the remote along.
        val back = remember { page.left == entry.id }
        val next = open.next == entry.id
        if (song != null && acts != null) SongLine(acts, songs, songs.indexOf(song), changes = changes, next = next)
        else Row(Modifier.fillMaxWidth().ruled(), verticalAlignment = Alignment.CenterVertically) {
            Row(Modifier.weight(1f).remoteFocus(back).clickable { page.left = entry.id; if (book != null) openBook(book.id) else if (video != null) openVideo(video) else episode?.let { openEpisode(it.id) } }
                .padding(if (isTv) 6.dp else 0.dp), Arrangement.spacedBy(10.dp), Alignment.CenterVertically) {
                if (book != null) BookCover(api, book, Modifier.width(52.dp)) else if (video != null) Still(video) { WidePicture(api, video, it) } else ShowCover(api, episode?.artworkUrl, episode?.showTitle.orEmpty(), Modifier.width(52.dp))
                Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
                    Text(title, maxLines = 2, overflow = TextOverflow.Ellipsis)
                    Quiet(book?.let { listOf(it.byline, it.heardLine).filter { part -> part.isNotEmpty() }.joinToString(" · ") }
                        ?: video?.entryLine ?: episode?.let { "${it.showTitle} · ${it.facts}" }.orEmpty(), 2)
                }
            }
            RowMenu(title, changes, next)
        }
        if (next) LaunchedEffect(Unit) { open.next = null }
    }
}

/** [manage] opens a page of the web UI, for admins; [gone]: the collection was deleted. */
internal fun LazyListScope.collection(api: Connection, page: Page, open: CollectionPage, columns: Int, manage: ((String) -> Unit)?, gone: () -> Unit, openBook: (Book) -> Unit) {
    val collection = open.collection
    item(key = "collection") {
        Refresh(open) { try { open.collection = api.phone.collection(collection.id) } catch (_: Gone) { gone() } }
        Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
            Text(collection.name, style = MaterialTheme.typography.headlineSmall)
            collection.description?.let { Text(it, Modifier.remoteStop()) }
            Quiet(bookCount(collection.bookCount) + " · shared with everyone who has this library")
            manage?.let { SideButton({ it("/collection/${collection.id}") }) { Text("Edit collection") } }
        }
    }
    val books = collection.books.orEmpty()
    if (books.isEmpty()) item { Text("No books in it yet.") }
    tileGrid(page, books, columns, Book::id, openBook) { book, modifier, click -> BookTile(api, book, book.lines, modifier, open = click) }
}

@Composable
internal fun AddToPlaylist(api: Connection, library: String?, book: String? = null, episode: String? = null, album: String? = null) {
    if (library == null) return
    var open by remember { mutableStateOf(false) }
    SideButton({ open = true }, Modifier.remoteFocus()) { Text("Add to playlist") }
    if (open) AddDialog(api, library, book, episode, album) { open = false }
}

/** Puts something in one of the profile's playlists that take it, or a new one. [all]: what it adds
 *  several of, as an album does its songs. */
@Composable
internal fun AddDialog(api: Connection, library: String, item: String? = null, episode: String? = null, album: String? = null, all: String? = "songs".takeIf { album != null }, close: () -> Unit) {
    val scope = rememberCoroutineScope()
    var playlists by remember { mutableStateOf<List<Playlist>?>(null) }
    /** Where it went from here: the server doesn't mark the playlists that hold all of something. */
    var added by remember { mutableStateOf(emptySet<String>()) }
    var name by remember { mutableStateOf("") }
    var busy by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }
    // The dialog covers the page, so it shows its own errors.
    fun attempt(message: String, block: suspend () -> Unit) {
        if (busy) return
        busy = true; error = null
        scope.launch {
            try { block() }
            catch (e: CancellationException) { throw e }
            catch (_: Exception) { error = message }
            finally { busy = false }
        }
    }
    suspend fun load() { playlists = api.phone.playlists(library, item, episode) }
    suspend fun add(to: String) = try { api.phone.addToPlaylist(to, item, episode, album); added += to } finally { load() }
    LaunchedEffect(Unit) { attempt("Could not load your playlists.") { load() } }
    AlertDialog(close, { TextButton(close, Modifier.remoteFocus()) { Text("Done") } }, title = { Text("Add to playlist") }, text = {
        // On a TV nothing turns itself off, or the remote would lose its place.
        Column(Modifier.verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(6.dp)) {
            if (playlists?.isEmpty() == true) Text("No playlists to add it to yet.")
            playlists.orEmpty().forEachIndexed { i, playlist -> key(playlist.id) {
                val has = playlist.contains == true || playlist.id in added
                TextButton({ if (!has) attempt("Could not add it." + all?.let { " Its $it may all be in there already." }.orEmpty()) { add(playlist.id) } },
                    Modifier.fillMaxWidth().remoteFocus(remember { i == 0 }), enabled = isTv || !has) {
                    Text((if (has) "✓ " else "") + playlist.name, Modifier.weight(1f), maxLines = 2, overflow = TextOverflow.Ellipsis)
                    Text(playlist.itemCount.toString())
                }
            } }
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                OutlinedTextField(name, { name = it.take(200) }, Modifier.weight(1f).remoteField().remoteFocus(playlists?.isEmpty() == true), label = { Text("New playlist") }, singleLine = true)
                TextButton({ if (name.isNotBlank()) attempt("Could not make the playlist.") {
                    val made = api.phone.createPlaylist(library, name.trim())
                    name = ""
                    add(made.id)
                } }, Modifier.remoteFocus(), enabled = isTv || name.isNotBlank()) { Text("Create") }
            }
            error?.let { Text(it, color = MaterialTheme.colorScheme.error) }
        }
    })
}
