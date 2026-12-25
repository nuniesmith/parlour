package org.parlour.phone

import ALBUM_SORTS
import DownloadLine
import Keep
import Likes
import LyricsPage
import MusicFilter
import MusicLibrary
import MusicPlayer
import MusicView
import Repeat
import SONG_SORTS
import albumCount
import androidx.compose.foundation.clickable
import androidx.compose.foundation.focusable
import androidx.compose.foundation.interaction.DragInteraction
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.focus.FocusDirection
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import clockTime
import discs
import facts
import kotlinx.coroutines.CancellationException
import names
import parlour.api.*

/** What every music page can do. [change] runs a request and shows its error. */
internal class MusicActs(
    val api: Connection, val page: Page, val likes: Likes, val player: MusicPlayer?,
    val play: (songs: List<Song>, index: Int?, shuffle: Boolean) -> Unit, val add: (songs: List<Song>, next: Boolean) -> Unit,
    val openAlbum: (String) -> Unit, val openArtist: (String) -> Unit, val openGenre: (library: String, genre: String) -> Unit,
    val openLyrics: () -> Unit, val keep: Keep?, val remove: (String) -> Unit, val evenOut: () -> Unit, val change: (suspend () -> Unit) -> Unit,
) {
    fun like(id: String, liked: Boolean) = change { likes.set(id, liked) }
}

private val Album.coverId get() = id.takeIf { hasCover }
private val Song.coverId get() = albumId.takeIf { hasCover }

private fun LazyListScope.albumGrid(acts: MusicActs, albums: List<Album>, columns: Int, line: (Album) -> String = { it.artists.names }) =
    tileGrid(acts.page, albums, columns, Album::id, { acts.openAlbum(it.id) }) { album, modifier, click ->
        Tile(album.title, line(album), modifier, click) { PosterCover(acts.api, album.coverId, album.title, Modifier.fillMaxWidth()) }
    }

private fun LazyListScope.artistGrid(acts: MusicActs, artists: List<MusicArtist>, columns: Int) =
    tileGrid(acts.page, artists, columns, MusicArtist::id, { acts.openArtist(it.id) }) { artist, modifier, click ->
        Tile(artist.name, artist.albumCount?.let(::albumCount).orEmpty(), modifier, click) { PosterCover(acts.api, artist.coverItemId, artist.name, Modifier.fillMaxWidth()) }
    }

/** One song: a press plays [songs] from it on. [album]: on its album's page, with numbers in place of covers.
 *  [changes]: what its playlist can do with it. [next]: the remote moves to its menu. */
@Composable
internal fun SongLine(acts: MusicActs, songs: List<Song>, index: Int, album: Album? = null, changes: List<Pair<String, () -> Unit>> = emptyList(), next: Boolean = false) {
    val song = songs[index]
    val on = acts.player?.song?.id == song.id
    val liked = acts.likes.has(song)
    var menu by remember { mutableStateOf(false) }
    var adding by remember { mutableStateOf(false) }
    song.libraryId?.takeIf { adding }?.let { AddDialog(acts.api, it, song.id) { adding = false } }
    if (menu) Menu(song.title, listOfNotNull(
        "Play next" to { acts.add(listOf(song), true) },
        "Add to queue" to { acts.add(listOf(song), false) },
        (if (liked) "Unlike" else "Like") to { acts.like(song.id, !liked) },
        if (song.libraryId != null) "Add to playlist" to { adding = true } else null,
        if (album == null) "Go to album" to { acts.page.left = song.id; acts.openAlbum(song.albumId) } else null,
    ) + song.artists.map { "Go to ${it.name}" to { acts.page.left = song.id; acts.openArtist(it.id) } } + changes) { menu = false }
    Row(verticalAlignment = Alignment.CenterVertically) {
        val back = remember { acts.page.left == song.id }
        Row(Modifier.weight(1f).remoteFocus(back).clickable { acts.page.left = song.id; acts.play(songs, index, false) }.padding(horizontal = if (isTv) 6.dp else 0.dp, vertical = 6.dp),
            Arrangement.spacedBy(10.dp), Alignment.CenterVertically) {
            if (album == null) PosterCover(acts.api, song.coverId, song.title, Modifier.width(44.dp))
            else Text(if (on) "♪" else song.number?.toString().orEmpty(), Modifier.width(28.dp), color = MaterialTheme.colorScheme.onSurfaceVariant)
            Column(Modifier.weight(1f)) {
                Text(song.title, color = if (on) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurface, maxLines = 2, overflow = TextOverflow.Ellipsis)
                val names = song.artists.names
                val line = if (album == null) listOf(names, song.album).filter { it.isNotEmpty() }.joinToString(" · ") else names.takeIf { it != album.artists.names }.orEmpty()
                if (line.isNotEmpty()) Quiet(line)
            }
            if (liked) Text("♥", Modifier.semantics { contentDescription = "Liked" }, color = MaterialTheme.colorScheme.primary)
            song.durationMs?.let { Quiet(clockTime(it)) }
        }
        TextButton({ menu = true }, Modifier.remoteFocus(next).semantics { contentDescription = "More for ${song.title}" }) { Text("⋯") }
    }
}

/** Where [Page.left] stands once the remote was put on the page's first button. */
internal const val STARTED = "started"

/** Once: coming up again from a long list shouldn't pull the remote here. */
@Composable
internal fun startHere(page: Page): Boolean {
    val start = remember { page.left == null }
    if (start) LaunchedEffect(Unit) { page.left = STARTED }
    return start
}

@OptIn(ExperimentalLayoutApi::class)
internal fun LazyListScope.musicLibrary(library: MusicLibrary, acts: MusicActs, columns: Int, loading: Pair<Boolean, () -> Unit>, enabled: Boolean, showLists: () -> Unit) {
    val filter = library.filter
    item(key = "music") {
        LaunchedEffect(library) {
            try { library.loadGenres() }
            catch (e: CancellationException) { throw e }
            catch (_: Exception) { /* Only the genre menu is missing. */ }
        }
        val start = startHere(acts.page)
        Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
            FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                MusicView.entries.forEach { view ->
                    FilterChip(filter.view == view, { library.show(filter.copy(view = view)) }, { Text(view.label) }, Modifier.remoteFocus(start && view == MusicView.Albums))
                }
            }
            filter.view.find?.let { find -> OutlinedTextField(filter.query, { library.show(filter.copy(query = it)) }, Modifier.fillMaxWidth().remoteField().remoteFocus(), label = { Text(find) }, singleLine = true,
                trailingIcon = if (isTv || filter.query.isEmpty()) null else ({ TextButton({ library.show(filter.copy(query = "")) }) { Text("Clear") } })) }
            if (filter.view == MusicView.Albums || filter.view == MusicView.Songs) FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                val albums = filter.view == MusicView.Albums
                Button({ acts.change { acts.play(library.shuffled(), 0, false) } }, Modifier.remoteFocus(), enabled = enabled && (library.albums.isNotEmpty() || library.songs.isNotEmpty())) { Text("Shuffle") }
                val sorts = if (albums) ALBUM_SORTS else SONG_SORTS
                val sort = sorts.indexOfFirst { it.first == if (albums) filter.albumSort else filter.songSort }
                Picker(sorts[sort].second, "Sort", sorts.map { it.second }, sort, filters = false) { i ->
                    library.show(if (albums) filter.copy(albumSort = sorts[i].first) else filter.copy(songSort = sorts[i].first))
                }
                if (!albums) FilterChip(filter.liked, { library.show(filter.copy(liked = !filter.liked)) }, { Text("Liked only") }, Modifier.align(Alignment.CenterVertically).remoteFocus())
                else if (library.genres.isNotEmpty()) Picker(filter.genre ?: "Genre", "Genre", listOf("All") + library.genres, library.genres.indexOf(filter.genre) + 1, filters = filter.genre != null) { i ->
                    library.show(filter.copy(genre = library.genres.getOrNull(i - 1)))
                }
            }
        }
    }
    when (filter.view) {
        MusicView.Albums -> albumGrid(acts, library.albums, columns)
        MusicView.Artists -> artistGrid(acts, library.artists, columns)
        MusicView.Playlists -> showLists()
        MusicView.Songs -> itemsIndexed(library.songs, key = { _, song -> song.id }) { index, _ -> SongLine(acts, library.songs, index) }
    }
    if (!library.done) item(key = "more") {
        Box(Modifier.fillMaxWidth().height(48.dp), contentAlignment = Alignment.Center) {
            if (loading.first) Retry("Could not load the music.", loading.second) else LinearProgressIndicator(Modifier.fillMaxWidth())
        }
    } else if (filter.view != MusicView.Playlists && library.albums.isEmpty() && library.artists.isEmpty() && library.songs.isEmpty()) item { Text(filter.nothing) }
}

@OptIn(ExperimentalLayoutApi::class)
internal fun LazyListScope.album(album: Album, acts: MusicActs, enabled: Boolean) {
    val songs = album.tracks.orEmpty()
    val player = acts.player?.takeIf { it.song?.albumId == album.id }
    item(key = "album") { Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
        val start = startHere(acts.page)
        Row(horizontalArrangement = Arrangement.spacedBy(GAP)) {
            PosterCover(acts.api, album.coverId, album.title, Modifier.width(130.dp), large = true)
            Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
                Text(album.title, style = MaterialTheme.typography.headlineSmall)
                album.artists.forEach { NameLink(acts.page, it.id, it.name, acts.openArtist) }
                Quiet(album.facts)
            }
        }
        if (songs.isNotEmpty()) acts.keep?.let { DownloadLine(it, album.id, false, album.title, album.artists.names, acts.remove, album = true) }
        val liked = acts.likes.has(album)
        FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            Button({ player?.toggle() ?: acts.play(songs, 0, false) }, Modifier.remoteFocus(start), enabled = songs.isNotEmpty()) { Text(if (player?.on == true) "Pause" else "Play") }
            OutlinedButton({ acts.play(songs, null, true) }, Modifier.remoteFocus(), enabled = songs.isNotEmpty()) { Text("Shuffle") }
            OutlinedButton({ acts.add(songs, false) }, Modifier.remoteFocus(), enabled = songs.isNotEmpty()) { Text("Add to queue") }
            if (songs.isNotEmpty()) AddToPlaylist(acts.api, album.libraryId, album = album.id)
            OutlinedButton({ acts.like(album.id, !liked) }, Modifier.remoteFocus()) { Text(if (liked) "♥ Liked" else "♡ Like") }
            album.genres.orEmpty().forEach { genre ->
                AssistChip({ acts.page.left = genre; acts.openGenre(album.libraryId, genre) }, { Text(genre) }, Modifier.align(Alignment.CenterVertically).remoteFocus(acts.page.left == genre), enabled = enabled)
            }
        }
    } }
    val discs = songs.discs()
    itemsIndexed(songs, key = { _, song -> song.id }) { index, song -> Column {
        discs[song.id]?.let { Text(it, Modifier.padding(vertical = 8.dp), style = MaterialTheme.typography.titleMedium) }
        SongLine(acts, songs, index, album)
    } }
}

internal fun LazyListScope.artist(artist: MusicArtist, acts: MusicActs, columns: Int, enabled: Boolean) {
    item(key = "artist") { Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        val start = startHere(acts.page)
        Text(artist.name, style = MaterialTheme.typography.headlineSmall)
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            Button({ acts.change { acts.play(acts.api.phone.songsBy(artist.id, false), 0, false) } }, Modifier.remoteFocus(start), enabled = enabled) { Text("Play") }
            OutlinedButton({ acts.change { acts.play(acts.api.phone.songsBy(artist.id, true), 0, false) } }, Modifier.remoteFocus(), enabled = enabled) { Text("Shuffle") }
        }
    } }
    val albums = artist.albums.orEmpty()
    if (albums.isNotEmpty()) item { Text("Albums", style = MaterialTheme.typography.titleLarge) }
    albumGrid(acts, albums, columns) { it.year?.toString().orEmpty() }
    val others = artist.appearsOn.orEmpty()
    if (others.isNotEmpty()) item { Text("Appears on", style = MaterialTheme.typography.titleLarge) }
    albumGrid(acts, others, columns)
}

/** The player's own page: the song, its controls and the queue. */
@OptIn(ExperimentalLayoutApi::class)
internal fun LazyListScope.nowPlaying(player: MusicPlayer, acts: MusicActs) {
    val song = player.song ?: return
    item(key = "song") { Column(Modifier.fillMaxWidth(), Arrangement.spacedBy(6.dp), Alignment.CenterHorizontally) {
        val start = startHere(acts.page)
        // On a TV the controls and the queue have to fit below it.
        PosterCover(acts.api, song.coverId, song.title, Modifier.widthIn(max = if (isTv) 130.dp else 280.dp).fillMaxWidth(), large = true)
        Text(song.title, style = MaterialTheme.typography.headlineSmall)
        FlowRow(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
            song.artists.forEach { NameLink(acts.page, it.id, it.name, acts.openArtist) }
            NameLink(acts.page, song.albumId, song.album, acts.openAlbum)
        }
        var dragged by remember(song.id) { mutableStateOf<Float?>(null) }
        val length = player.length
        val shown = (dragged?.toLong() ?: player.position).coerceIn(0, length.coerceAtLeast(0))
        if (isTv) LinearProgressIndicator({ if (length > 0) shown.toFloat() / length else 0f }, Modifier.fillMaxWidth())
        else Slider(shown.toFloat(), { dragged = it }, Modifier.semantics { contentDescription = "Position in the song" }, enabled = length > 0 && !player.preparing,
            valueRange = 0f..length.coerceAtLeast(1).toFloat(), onValueChangeFinished = { dragged?.let { player.seek(it.toLong()) }; dragged = null })
        Row(Modifier.fillMaxWidth(), Arrangement.SpaceBetween) { Quiet(clockTime(shown)); Quiet(clockTime(length)) }
        Row(Modifier.fillMaxWidth(), Arrangement.SpaceEvenly, Alignment.CenterVertically) {
            OutlinedButton(player::previous, Modifier.remoteFocus()) { Text("Previous") }
            Button(player::toggle, Modifier.remoteFocus(start)) { Text(if (player.on) "Pause" else "Play") }
            // Never disabled: the remote would lose its place on the last song.
            OutlinedButton(player::next, Modifier.remoteFocus()) { Text("Next") }
        }
        if (player.preparing) Quiet("The server is converting this song for this device. It is kept once made.")
        player.error?.let { Text(it, color = MaterialTheme.colorScheme.error) }
        val liked = acts.likes.has(song)
        FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            FilterChip(liked, { acts.like(song.id, !liked) }, { Text(if (liked) "♥ Liked" else "♡ Like") }, Modifier.remoteFocus())
            FilterChip(player.shuffled, player::shuffle, { Text("Shuffle") }, Modifier.remoteFocus())
            FilterChip(player.repeat != Repeat.Off, player::repeatNext, { Text(when (player.repeat) { Repeat.Off -> "Repeat"; Repeat.All -> "Repeat all"; Repeat.One -> "Repeat song" }) }, Modifier.remoteFocus())
            FilterChip(player.even, acts.evenOut, { Text("Even volume") }, Modifier.remoteFocus())
            FilterChip(false, acts.openLyrics, { Text("Lyrics") }, Modifier.remoteFocus(acts.page.left == "lyrics"))
        }
    } }
    item { Text("Queue", style = MaterialTheme.typography.titleLarge) }
    itemsIndexed(player.queue.songs, key = { _, entry -> entry.key }) { index, entry ->
        val here = index == player.queue.index
        val focus = LocalFocusManager.current
        Row(Modifier.alpha(if (index < player.queue.index) 0.6f else 1f), verticalAlignment = Alignment.CenterVertically) {
            Column(Modifier.weight(1f).remoteFocus().clickable { player.jump(entry.key) }.padding(horizontal = if (isTv) 6.dp else 0.dp, vertical = 6.dp)) {
                Text(entry.song.title, color = if (here) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurface, maxLines = 1, overflow = TextOverflow.Ellipsis)
                Quiet(entry.song.artists.names)
            }
            if (!here) TextButton({
                // This row goes away, so the remote moves on first.
                if (isTv && !focus.moveFocus(FocusDirection.Down)) focus.moveFocus(FocusDirection.Up)
                player.remove(entry.key)
            }, Modifier.remoteFocus().semantics { contentDescription = "Remove ${entry.song.title} from the queue" }) { Text("✕") }
        }
    }
}

/** Above the lines of what [player] sings, as a transcript's head is. */
@Composable
internal fun LyricsHead(api: Connection, page: LyricsPage, list: LazyListState, player: MusicPlayer) {
    val song = player.song ?: return
    val now = page.now(player)
    var tries by remember { mutableIntStateOf(0) }
    var failed by remember { mutableStateOf(false) }
    LaunchedEffect(page, song.id, tries) {
        failed = false
        try { page.load(api.phone, song.id) }
        catch (e: CancellationException) { throw e }
        catch (_: Exception) { failed = true }
    }
    LaunchedEffect(page) { list.interactionSource.interactions.collect { if (it is DragInteraction.Start) page.follow = false } }
    LaunchedEffect(page, page.lines) { if (page.lines != null) list.scrollToItem(0) }
    LaunchedEffect(page, now, page.follow) {
        if (now < 0 || !page.follow) return@LaunchedEffect
        list.animateScrollToItem(now, -list.layoutInfo.viewportSize.height / 3)
        // The remote goes along, unless it is on something else.
        if (isTv && page.at != null && page.at != now) page.aim = now
    }
    Column(Modifier.fillMaxWidth().padding(bottom = 8.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
        Text(song.title, style = MaterialTheme.typography.headlineSmall)
        Quiet(song.artists.names, 1)
        if (page.timed) FilterChip(page.follow, { page.follow = !page.follow }, { Text("Follow the song") }, Modifier.remoteFocus(true))
        if (failed) Retry("Could not load the lyrics.") { tries++ }
        else if (page.lines == null) LinearProgressIndicator(Modifier.fillMaxWidth())
        else if (page.lines!!.isEmpty()) Quiet("This song has no lyrics.")
    }
}

internal fun LazyListScope.lyrics(page: LyricsPage, player: MusicPlayer) {
    val now = page.now(player)
    itemsIndexed(page.lines.orEmpty()) { i, line ->
        val at = line.startMs
        val remote = if (!isTv) Modifier else Modifier.onFocusChanged {
            if (it.hasFocus) {
                page.at = i
                if (page.aim == i) page.aim = null else if (i != page.now(player)) page.follow = false
            } else if (page.at == i) page.at = null
        }.remoteFocus(page.aim == i || i == 0 && at == null)
        val color = when { at == null || i > now -> MaterialTheme.colorScheme.onSurface; i == now -> MaterialTheme.colorScheme.primary; else -> MaterialTheme.colorScheme.onSurfaceVariant }
        Text(line.text.ifEmpty { if (at == null) "" else "♪" },
            Modifier.fillMaxWidth().then(remote).then(if (at != null) Modifier.clickable { page.follow = true; player.seek(at) }.semantics { selected = i == now } else if (isTv) Modifier.focusable() else Modifier)
                .padding(horizontal = if (isTv) 8.dp else 0.dp, vertical = if (at == null) 2.dp else 8.dp), color, style = MaterialTheme.typography.titleMedium)
    }
}

/** Music that a search found. */
internal fun LazyListScope.musicFound(hits: MusicHits, acts: MusicActs) {
    tileShelf(acts.page, "Artists", hits.artists, MusicArtist::id, { acts.openArtist(it.id) }) { artist, modifier, click ->
        Tile(artist.name, artist.albumCount?.let(::albumCount).orEmpty(), modifier, click) { PosterCover(acts.api, artist.coverItemId, artist.name, Modifier.fillMaxWidth()) }
    }
    tileShelf(acts.page, "Albums", hits.albums, Album::id, { acts.openAlbum(it.id) }) { album, modifier, click ->
        Tile(album.title, album.artists.names, modifier, click) { PosterCover(acts.api, album.coverId, album.title, Modifier.fillMaxWidth()) }
    }
    val songs = hits.tracks.orEmpty()
    if (songs.isNotEmpty()) item { Text("Songs", style = MaterialTheme.typography.titleLarge) }
    itemsIndexed(songs, key = { _, song -> "song ${song.id}" }) { index, _ -> SongLine(acts, songs, index) }
}
