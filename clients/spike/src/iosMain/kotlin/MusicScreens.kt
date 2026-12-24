import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.interaction.DragInteraction
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.rememberScrollState
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.CancellationException
import parlour.api.*

private val GAP = 14.dp

internal class AlbumPage(album: Album) { var album by mutableStateOf(album) }
internal class ArtistPage(artist: MusicArtist) { var artist by mutableStateOf(artist) }

/** What every music page can do. [change] runs a request and shows its error. */
internal class MusicActs(
    val api: Phone, val likes: Likes, val player: MusicPlayer?,
    val play: (songs: List<Song>, index: Int?, shuffle: Boolean) -> Unit, val add: (songs: List<Song>, next: Boolean) -> Unit,
    val openAlbum: (String) -> Unit, val openArtist: (String) -> Unit, val openGenre: (library: String, genre: String) -> Unit,
    val openLyrics: () -> Unit, val keep: Keep?, val remove: (String) -> Unit, val change: (suspend () -> Unit) -> Unit,
) {
    fun like(id: String, liked: Boolean) = change { likes.set(id, liked) }
}

@Composable
private fun MusicTile(api: Phone, cover: String?, name: String, line: String, enabled: Boolean, modifier: Modifier, open: () -> Unit) =
    Column(modifier.clickable(enabled = enabled, onClick = open)) {
        PosterCover(api, cover, name, Modifier.fillMaxWidth())
        Spacer(Modifier.height(8.dp))
        Text(name, style = MaterialTheme.typography.titleSmall, maxLines = 2, overflow = TextOverflow.Ellipsis)
        Quiet(line)
    }

private val Album.coverId get() = id.takeIf { hasCover }

private fun LazyListScope.albumGrid(acts: MusicActs, albums: List<Album>, columns: Int, enabled: Boolean, line: (Album) -> String = { it.artists.names }) =
    tileGrid(albums, columns) { album, modifier -> MusicTile(acts.api, album.coverId, album.title, line(album), enabled, modifier) { acts.openAlbum(album.id) } }

private fun LazyListScope.artistGrid(acts: MusicActs, artists: List<MusicArtist>, columns: Int, enabled: Boolean) =
    tileGrid(artists, columns) { artist, modifier ->
        MusicTile(acts.api, artist.coverItemId, artist.name, artist.albumCount?.let(::albumCount).orEmpty(), enabled, modifier) { acts.openArtist(artist.id) }
    }

/** One song: a tap plays [songs] from it on. [album]: on its album's page, with numbers in place of covers.
 *  [changes]: what its playlist can do with it. */
@Composable
internal fun SongLine(acts: MusicActs, songs: List<Song>, index: Int, enabled: Boolean, album: Album? = null, changes: List<Pair<String, () -> Unit>> = emptyList()) {
    val song = songs[index]
    val on = acts.player?.song?.id == song.id
    val liked = acts.likes.has(song)
    var adding by remember { mutableStateOf(false) }
    song.libraryId?.takeIf { adding }?.let { AddDialog(acts.api, it, song.id) { adding = false } }
    Row(verticalAlignment = Alignment.CenterVertically) {
        Row(Modifier.weight(1f).clickable(enabled = enabled) { acts.play(songs, index, false) }.padding(vertical = 4.dp),
            horizontalArrangement = Arrangement.spacedBy(10.dp), verticalAlignment = Alignment.CenterVertically) {
            if (album == null) PosterCover(acts.api, song.albumId.takeIf { song.hasCover }, song.title, Modifier.width(44.dp))
            else Text(if (on) "♪" else song.number?.toString().orEmpty(), Modifier.width(28.dp), color = MaterialTheme.colorScheme.onSurfaceVariant)
            Column(Modifier.weight(1f)) {
                Text(song.title, color = if (on) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurface, maxLines = 2, overflow = TextOverflow.Ellipsis)
                val names = song.artists.names
                val line = if (album == null) listOf(names, song.album).filter { it.isNotEmpty() }.joinToString(" · ") else names.takeIf { it != album.artists.names }.orEmpty()
                if (line.isNotEmpty()) Text(line, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
            if (liked) Text("♥", Modifier.semantics { contentDescription = "Liked" }, color = MaterialTheme.colorScheme.primary)
            song.durationMs?.let { Quiet(clockTime(it)) }
        }
        Spacer(Modifier.width(8.dp))
        Picker("⋯", listOfNotNull(
            "Play next" to { acts.add(listOf(song), true) },
            "Add to queue" to { acts.add(listOf(song), false) },
            (if (liked) "Unlike" else "Like") to { acts.like(song.id, !liked) },
            if (song.libraryId != null) "Add to playlist" to { adding = true } else null,
            if (album == null) "Go to album" to { acts.openAlbum(song.albumId) } else null,
        ) + song.artists.map { "Go to ${it.name}" to { acts.openArtist(it.id) } } + changes, "More for ${song.title}", enabled)
    }
}

@OptIn(ExperimentalLayoutApi::class)
internal fun LazyListScope.musicLibrary(library: MusicLibrary, acts: MusicActs, columns: Int, enabled: Boolean, showLists: () -> Unit) {
    val filter = library.filter
    item(key = "music") {
        LaunchedEffect(library) {
            try { library.loadGenres() }
            catch (e: CancellationException) { throw e }
            catch (_: Exception) { /* Only the genre menu is missing. */ }
        }
        Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
            FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                MusicView.entries.forEach { view -> FilterChip(filter.view == view, { library.show(filter.copy(view = view)) }, { Text(view.label) }) }
            }
            filter.view.find?.let { find -> OutlinedTextField(filter.query, { library.show(filter.copy(query = it)) }, Modifier.fillMaxWidth(), label = { Text(find) }, singleLine = true,
                trailingIcon = { if (filter.query.isNotEmpty()) TextButton({ library.show(filter.copy(query = "")) }) { Text("Clear") } }) }
            if (filter.view == MusicView.Albums || filter.view == MusicView.Songs) Row(Modifier.horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
                Button({ acts.change { acts.play(library.shuffled(), 0, false) } }, enabled = enabled && (library.albums.isNotEmpty() || library.songs.isNotEmpty())) { Text("Shuffle") }
                val albums = filter.view == MusicView.Albums
                val sorts = if (albums) ALBUM_SORTS else SONG_SORTS
                val sort = sorts.first { it.first == if (albums) filter.albumSort else filter.songSort }.second
                Picker(sort, sorts.map { (id, label) -> label to { library.show(if (albums) filter.copy(albumSort = id) else filter.copy(songSort = id)) } }, "Sort: $sort")
                if (!albums) FilterChip(filter.liked, { library.show(filter.copy(liked = !filter.liked)) }, { Text("Liked only") })
                else if (library.genres.isNotEmpty()) Picker(filter.genre ?: "Genre", listOf("All" to { library.show(filter.copy(genre = null)) }) +
                    library.genres.map { it to { library.show(filter.copy(genre = it)) } }, "Genre: ${filter.genre ?: "all"}")
            }
        }
    }
    when (filter.view) {
        MusicView.Albums -> albumGrid(acts, library.albums, columns, enabled)
        MusicView.Artists -> artistGrid(acts, library.artists, columns, enabled)
        MusicView.Playlists -> showLists()
        MusicView.Songs -> itemsIndexed(library.songs, key = { _, song -> song.id }) { index, _ -> SongLine(acts, library.songs, index, enabled) }
    }
    if (library.done) { if (filter.view != MusicView.Playlists && library.albums.isEmpty() && library.artists.isEmpty() && library.songs.isEmpty()) item { Text(filter.nothing) } }
    else item(key = "more") {
        // Composed only near the end of the list, so scrolling asks for the next page.
        var tries by remember { mutableStateOf(0) }
        var failed by remember { mutableStateOf(false) }
        LaunchedEffect(filter, library.pages, tries) {
            failed = false
            try { library.more() }
            catch (e: CancellationException) { throw e }
            catch (_: Exception) { failed = true }
        }
        Box(Modifier.fillMaxWidth().height(48.dp), contentAlignment = Alignment.Center) {
            if (failed) Retry("Could not load the music.") { tries++ } else LinearProgressIndicator(Modifier.fillMaxWidth())
        }
    }
}

@OptIn(ExperimentalLayoutApi::class)
internal fun LazyListScope.album(page: AlbumPage, acts: MusicActs, enabled: Boolean) {
    val album = page.album
    val songs = album.tracks.orEmpty()
    val player = acts.player?.takeIf { it.song?.albumId == album.id }
    item(key = "album") { Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
        Row(horizontalArrangement = Arrangement.spacedBy(GAP)) {
            PosterCover(acts.api, album.coverId, album.title, Modifier.width(130.dp))
            Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
                Text(album.title, style = MaterialTheme.typography.headlineSmall)
                album.artists.forEach { NameLink(it.name, enabled) { acts.openArtist(it.id) } }
                Quiet(album.facts)
            }
        }
        if (songs.isNotEmpty()) acts.keep?.let { DownloadLine(it, album.id, false, album.title, album.artists.names, acts.remove, album = true) }
        val liked = acts.likes.has(album)
        FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            Button({ player?.toggle() ?: acts.play(songs, 0, false) }, enabled = enabled && songs.isNotEmpty()) { Text(if (player?.on == true) "Pause" else "Play") }
            OutlinedButton({ acts.play(songs, null, true) }, enabled = enabled && songs.isNotEmpty()) { Text("Shuffle") }
            OutlinedButton({ acts.add(songs, false) }, enabled = enabled && songs.isNotEmpty()) { Text("Add to queue") }
            AddToPlaylist(acts.api, album.libraryId, album = album.id, enabled = enabled && songs.isNotEmpty())
            OutlinedButton({ acts.like(album.id, !liked) }, enabled = enabled) { Text(if (liked) "♥ Liked" else "♡ Like") }
            album.genres.orEmpty().forEach { genre -> AssistChip({ acts.openGenre(album.libraryId, genre) }, { Text(genre) }, enabled = enabled) }
        }
    } }
    val discs = songs.discs()
    itemsIndexed(songs, key = { _, song -> song.id }) { index, song -> Column {
        discs[song.id]?.let { Text(it, Modifier.padding(vertical = 8.dp), style = MaterialTheme.typography.titleMedium) }
        SongLine(acts, songs, index, enabled, album)
    } }
}

internal fun LazyListScope.artist(page: ArtistPage, acts: MusicActs, columns: Int, enabled: Boolean) {
    val artist = page.artist
    item(key = "artist") { Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Text(artist.name, style = MaterialTheme.typography.headlineMedium)
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            Button({ acts.change { acts.play(acts.api.songsBy(artist.id, false), 0, false) } }, enabled = enabled) { Text("Play") }
            OutlinedButton({ acts.change { acts.play(acts.api.songsBy(artist.id, true), 0, false) } }, enabled = enabled) { Text("Shuffle") }
        }
    } }
    val albums = artist.albums.orEmpty()
    if (albums.isNotEmpty()) item { Text("Albums", style = MaterialTheme.typography.titleLarge) }
    albumGrid(acts, albums, columns, enabled) { it.year?.toString().orEmpty() }
    val others = artist.appearsOn.orEmpty()
    if (others.isNotEmpty()) item { Text("Appears on", style = MaterialTheme.typography.titleLarge) }
    albumGrid(acts, others, columns, enabled)
}

/** The player's own page: the song, its controls and the queue. */
@OptIn(ExperimentalLayoutApi::class)
internal fun LazyListScope.nowPlaying(player: MusicPlayer, acts: MusicActs, enabled: Boolean) {
    val song = player.song ?: return
    item(key = "song") { Column(Modifier.fillMaxWidth(), horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(6.dp)) {
        PosterCover(acts.api, song.albumId.takeIf { song.hasCover }, song.title, Modifier.widthIn(max = 280.dp).fillMaxWidth())
        Text(song.title, style = MaterialTheme.typography.headlineSmall)
        FlowRow(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
            song.artists.forEach { NameLink(it.name, enabled) { acts.openArtist(it.id) } }
            NameLink(song.album, enabled) { acts.openAlbum(song.albumId) }
        }
        var dragged by remember(song.id) { mutableStateOf<Float?>(null) }
        val length = player.length
        val shown = (dragged?.toLong() ?: player.position).coerceIn(0, length.coerceAtLeast(0))
        Slider(shown.toFloat(), { dragged = it }, Modifier.semantics { contentDescription = "Position in the song" }, enabled = length > 0 && !player.preparing,
            valueRange = 0f..length.coerceAtLeast(1).toFloat(), onValueChangeFinished = { dragged?.let { player.seek(it.toLong()) }; dragged = null })
        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) { Quiet(clockTime(shown)); Quiet(clockTime(length)) }
        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceEvenly, verticalAlignment = Alignment.CenterVertically) {
            OutlinedButton(player::previous) { Text("Previous") }
            Button(player::toggle) { Text(if (player.on) "Pause" else "Play") }
            OutlinedButton(player::next, enabled = player.queue.after(player.repeat, ended = false) != null) { Text("Next") }
        }
        if (player.preparing) Quiet("The server is converting this song for this device. It is kept once made.")
        player.error?.let { Text(it, color = MaterialTheme.colorScheme.error) }
        val liked = acts.likes.has(song)
        FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            FilterChip(liked, { acts.like(song.id, !liked) }, { Text(if (liked) "♥ Liked" else "♡ Like") }, enabled = enabled)
            FilterChip(player.shuffled, player::shuffle, { Text("Shuffle") })
            FilterChip(player.repeat != Repeat.Off, player::repeatNext, { Text(when (player.repeat) { Repeat.Off -> "Repeat"; Repeat.All -> "Repeat all"; Repeat.One -> "Repeat song" }) })
            FilterChip(player.even, { player.evenOut(!player.even); saveEven(player.even) }, { Text("Even volume") })
            FilterChip(false, acts.openLyrics, { Text("Lyrics") })
        }
    } }
    item { Text("Queue", style = MaterialTheme.typography.titleLarge) }
    itemsIndexed(player.queue.songs, key = { _, entry -> entry.key }) { index, entry ->
        val here = index == player.queue.index
        Row(Modifier.alpha(if (index < player.queue.index) 0.6f else 1f), verticalAlignment = Alignment.CenterVertically) {
            Column(Modifier.weight(1f).clickable { player.jump(entry.key) }.padding(vertical = 6.dp)) {
                Text(entry.song.title, color = if (here) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurface, maxLines = 1, overflow = TextOverflow.Ellipsis)
                Quiet(entry.song.artists.names)
            }
            if (!here) TextButton({ player.remove(entry.key) }, Modifier.semantics { contentDescription = "Remove ${entry.song.title} from the queue" }) { Text("✕") }
        }
    }
}

/** What the song playing says, with [player] under it in the bar. */
@OptIn(ExperimentalFoundationApi::class)
internal fun LazyListScope.lyrics(api: Phone, page: LyricsPage, list: LazyListState, player: MusicPlayer) {
    val song = player.song ?: return
    val now = page.now(player)
    stickyHeader(key = "lyrics") {
        var tries by remember { mutableStateOf(0) }
        var failed by remember { mutableStateOf(false) }
        LaunchedEffect(page, song.id, tries) {
            failed = false
            try { page.load(api, song.id) }
            catch (e: CancellationException) { throw e }
            catch (_: Exception) { failed = true }
        }
        LaunchedEffect(page) { list.interactionSource.interactions.collect { if (it is DragInteraction.Start) page.follow = false } }
        LaunchedEffect(page, page.lines) { if (page.lines != null) list.scrollToItem(0) }
        // Below this header, which is the list's first item.
        LaunchedEffect(page, now, page.follow) { if (now >= 0 && page.follow) list.animateScrollToItem(now + 1, -list.layoutInfo.viewportSize.height / 3) }
        Column(Modifier.fillMaxWidth().background(MaterialTheme.colorScheme.background).padding(bottom = 8.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
            Text(song.title, style = MaterialTheme.typography.headlineSmall)
            Quiet(song.artists.names)
            if (page.timed) FilterChip(page.follow, { page.follow = !page.follow }, { Text("Follow the song") })
            if (failed) Retry("Could not load the lyrics.") { tries++ }
            else if (page.lines == null) LinearProgressIndicator(Modifier.fillMaxWidth())
            else if (page.lines!!.isEmpty()) Quiet("This song has no lyrics.")
        }
    }
    itemsIndexed(page.lines.orEmpty()) { i, line ->
        val at = line.startMs
        val text = line.text.ifEmpty { if (at == null) "" else "♪" }
        val color = when { at == null || i > now -> MaterialTheme.colorScheme.onSurface; i == now -> MaterialTheme.colorScheme.primary; else -> MaterialTheme.colorScheme.onSurfaceVariant }
        Text(text, Modifier.fillMaxWidth().then(if (at == null) Modifier else Modifier.clickable { page.follow = true; player.seek(at) }.semantics { selected = i == now })
            .padding(vertical = if (at == null) 2.dp else 8.dp), color, style = MaterialTheme.typography.titleMedium)
    }
}

/** Music that a search found. */
internal fun LazyListScope.musicFound(hits: MusicHits, acts: MusicActs, columns: Int, enabled: Boolean) {
    val artists = hits.artists.orEmpty()
    if (artists.isNotEmpty()) item { Text("Artists", style = MaterialTheme.typography.titleLarge) }
    artistGrid(acts, artists, columns, enabled)
    val albums = hits.albums.orEmpty()
    if (albums.isNotEmpty()) item { Text("Albums", style = MaterialTheme.typography.titleLarge) }
    albumGrid(acts, albums, columns, enabled)
    val songs = hits.tracks.orEmpty()
    if (songs.isNotEmpty()) item { Text("Songs", style = MaterialTheme.typography.titleLarge) }
    itemsIndexed(songs, key = { _, song -> "song ${song.id}" }) { index, _ -> SongLine(acts, songs, index, enabled) }
}

/** Always in reach while music is loaded. */
@Composable
internal fun MiniMusic(api: Phone, player: MusicPlayer, open: () -> Unit, close: () -> Unit) {
    val song = player.song ?: return
    MiniBar({ PosterCover(api, song.albumId.takeIf { song.hasCover }, song.title, Modifier.width(44.dp)) }, song.title,
        player.error ?: if (player.preparing) "Preparing…" else song.artists.names,
        if (player.on) "Pause" else "Play", player::toggle, open, close, wrong = player.error != null)
}
