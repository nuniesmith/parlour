import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import parlour.api.Channel
import parlour.api.Tv
import parlour.api.TvOrder
import parlour.api.TvPlaying
import parlour.api.Video

/** How often a phone asks what the TVs play, in view. */
private const val LOOK = 2_000L

/** What a film or an episode is called on the other screen, as in Continue watching. */
internal fun Video.onTv(position: Long = 0, paused: Boolean = false, loading: Boolean = true, problem: String? = null, length: Long? = durationMs, next: Boolean = false) =
    TvPlaying(title = seriesTitle ?: title, line = tileLine, artwork = posterId?.let(::posterPath), positionMs = position, durationMs = length, paused = paused, loading = loading, problem = problem, next = next)

/** A channel, by what is on. */
internal fun Channel.onTv(paused: Boolean = false, loading: Boolean = true, problem: String? = null) =
    TvPlaying(title = label, line = now?.title, artwork = logoUrl?.removePrefix("/api/v1/"), positionMs = 0, paused = paused, loading = loading, problem = problem, next = false)

/** This phone as the remote of a TV (D190). What is played goes to [tv] for as long as there is one.
 *  [scope]: an order goes on when the page with its button is gone. */
@Stable
internal class Remote(private val phone: Phone, private val scope: CoroutineScope, private val clock: () -> Long = monotonic()) {
    /** The TVs that are on; null until the server said. */
    var tvs by mutableStateOf<List<Tv>?>(null)
        private set
    var tv by mutableStateOf<Tv?>(null)
        private set
    /** Why the last order wasn't done, or that the TV went off. */
    var problem by mutableStateOf<String?>(null)
        private set
    /** Counts what began or ended there, for the pages that show how far it was watched. */
    var changes by mutableIntStateOf(0)
        private set
    private var heard = 0L
    private var failed = 0L
    /** Orders given so far, and those the TV hasn't done yet. */
    private var orders = 0
    private var waiting = 0
    private val line = Mutex()

    fun take(chosen: Tv) { problem = null; hear(chosen) }

    /** Plays here again. The TV goes on. */
    fun leave() { tv = null; problem = null }

    suspend fun look() {
        val before = orders
        val all = try { phone.televisions() }
            catch (e: CancellationException) { throw e }
            catch (_: Exception) { return /* Asked again in a moment. */ }
        // The buttons already show what an order comes to; this may be from before it.
        if (waiting > 0 || before != orders) return
        tvs = all
        if (clock() - failed > 5_000) problem = problem.takeIf { tv == null }
        val mine = tv ?: return
        all.find { it.id == mine.id }?.let(::hear) ?: run { tv = null; changes++; problem = "${mine.name} is no longer on." }
    }

    /** [list]: the playlist it is played from (D189). [file]: one of the edition that was chosen (D158). */
    fun watch(video: Video, list: String? = null, file: String? = null) =
        give(TvOrder(action = "watch", itemId = video.id, playlistId = list, fileId = file), video.onTv())
    fun tune(channel: Channel) = give(TvOrder(action = "tune", channelId = channel.id), channel.onTv())

    fun toggle() = with { give(TvOrder(action = if (it.paused) "resume" else "pause"), it.copy(positionMs = place(), paused = !it.paused, problem = null)) }
    fun seek(to: Long) = with { playing ->
        val at = to.coerceIn(0, playing.durationMs ?: Long.MAX_VALUE)
        give(TvOrder(action = "seek", positionMs = at), playing.copy(positionMs = at))
    }
    fun skip(seconds: Int) = seek(place() + seconds * 1000L)
    fun next() = with { give(TvOrder(action = "next"), it.copy(positionMs = place(), loading = true)) }
    fun stop() = give(TvOrder(action = "stop"), null)

    /** Where it is by now. */
    fun place(): Long = tv?.playing?.let { (it.positionMs + if (it.paused || it.loading) 0 else clock() - heard).coerceAtMost(it.durationMs ?: Long.MAX_VALUE) } ?: 0

    private fun with(act: (TvPlaying) -> Unit) { tv?.playing?.let(act) }

    private fun hear(now: Tv) {
        if (tv?.playing?.run { title to line } != now.playing?.run { title to line }) changes++
        heard = clock()
        tv = now
    }

    /** [expected]: what the TV plays once it did it, shown at once. */
    private fun give(order: TvOrder, expected: TvPlaying?) {
        val to = tv ?: return
        problem = null
        orders++; waiting++
        hear(to.copy(playing = expected))
        scope.launch {
            // One after another, as they were pressed.
            val now = try { line.withLock { phone.order(to.id, order) } }
                catch (e: CancellationException) { throw e }
                catch (_: Exception) { null }
            waiting--
            if (tv?.id != to.id) return@launch
            if (now == null) { failed = clock(); problem = "${to.name} isn’t answering. Check that Parlour is open on it." }
            else if (waiting == 0) hear(now)
        }
    }
}

/** Keeps [remote] current while the app is in view. [choosing]: its page is open. */
@Composable
internal fun Following(remote: Remote?, choosing: Boolean) {
    if (remote != null && (choosing || remote.tv != null)) Every(LOOK, remote) { remote.look() }
}

/** Chooses the TV that what is played goes to; amber while there is one. */
@Composable
internal fun TvButton(remote: Remote, enabled: Boolean, open: () -> Unit) = IconButton(open, enabled = enabled) {
    Icon(Icons.screen, remote.tv?.let { "Remote for ${it.name}" } ?: "Play on a TV", tint = if (remote.tv == null) MaterialTheme.colorScheme.onSurface else MaterialTheme.colorScheme.primary)
}

/** A title's Play on a phone, saying where it goes. */
@Composable
internal fun PlayRow(label: String, enabled: Boolean, remote: Remote?, tvs: () -> Unit, play: () -> Unit) = Row(verticalAlignment = Alignment.CenterVertically) {
    Button(play, Modifier.weight(1f), enabled = enabled) { Text(if (remote?.tv == null) label else "$label on TV") }
    if (remote != null) TvButton(remote, true, tvs)
}

/** The TV's picture, as large as it fits, or its icon. */
@Composable
private fun Shown(path: String?, modifier: Modifier, picture: @Composable (String, Modifier) -> Unit) = Box(modifier, Alignment.Center) {
    if (path == null) Icon(Icons.screen, null, tint = MaterialTheme.colorScheme.primary) else picture(path, Modifier.fillMaxSize())
}

/** Over the tab bar while what is played goes to a TV, or once that just went off. [open]: its page. */
@Composable
internal fun TvBar(remote: Remote, open: (() -> Unit)?, picture: @Composable (String, Modifier) -> Unit) {
    val tv = remote.tv
    val playing = tv?.playing
    val wrong = remote.problem ?: playing?.problem
    if (tv == null && wrong == null) return
    Row(Modifier.fillMaxWidth().padding(vertical = 8.dp).clip(RoundedCornerShape(12.dp)).background(MaterialTheme.colorScheme.surface)
        .then(if (open == null) Modifier else Modifier.clickable(onClick = open)).padding(8.dp), verticalAlignment = Alignment.CenterVertically) {
        Shown(playing?.artwork, Modifier.size(44.dp), picture)
        Column(Modifier.weight(1f).padding(horizontal = 10.dp)) {
            (playing?.title ?: tv?.name)?.let { Text(it, style = MaterialTheme.typography.titleSmall, maxLines = 1, overflow = TextOverflow.Ellipsis) }
            Text(wrong ?: if (playing == null) "What you play starts there" else "On ${tv.name}" + playing.standing, style = MaterialTheme.typography.bodySmall,
                maxLines = if (wrong == null) 1 else 3, overflow = TextOverflow.Ellipsis, color = if (wrong == null) MaterialTheme.colorScheme.onSurfaceVariant else MaterialTheme.colorScheme.error)
        }
        if (playing != null) TextButton(remote::toggle) { Text(if (playing.paused) "Play" else "Pause") }
        else TextButton(remote::leave, Modifier.semantics { contentDescription = if (tv == null) "Close" else "Disconnect from ${tv.name}" }) { Text("✕") }
    }
}

private val TvPlaying.standing get() = if (loading) " · Starting…" else if (paused) " · Paused" else ""

/** The TVs that are on, or the buttons of the one that was taken. [viewer]: who has to be chosen there. */
internal fun LazyListScope.televisions(remote: Remote, viewer: String, taken: (Tv) -> Unit, picture: @Composable (String, Modifier) -> Unit) {
    val tv = remote.tv
    item(key = "tv") { Text(tv?.name ?: "Play on a TV", style = MaterialTheme.typography.headlineSmall) }
    (remote.problem ?: tv?.playing?.problem)?.let { item(key = "wrong") { Text(it, color = MaterialTheme.colorScheme.error) } }
    if (tv != null) {
        item(key = "remote") { Buttons(remote, tv, picture) }
        return
    }
    val all = remote.tvs
    if (!all.isNullOrEmpty()) item(key = "what") { Text("What you play goes to the TV you choose. This phone is its remote.") }
    else item(key = "none") { Text(if (all == null) "Looking for TVs…" else "No TV is on. Open Parlour on your TV and choose $viewer there. It shows up here by itself.") }
    items(all.orEmpty(), key = { it.id }) { found ->
        Row(Modifier.fillMaxWidth().clip(RoundedCornerShape(12.dp)).background(MaterialTheme.colorScheme.surface).clickable(role = Role.Button) { remote.take(found); taken(found) }.padding(14.dp),
            Arrangement.spacedBy(14.dp), Alignment.CenterVertically) {
            Icon(Icons.screen, null, tint = MaterialTheme.colorScheme.primary)
            Column { Text(found.name); Quiet(found.playing?.let { "Playing ${it.title}" } ?: "Ready") }
        }
    }
}

@Composable
private fun Buttons(remote: Remote, tv: Tv, picture: @Composable (String, Modifier) -> Unit) = Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
    val playing = tv.playing
    if (playing == null) Text("Nothing is playing. Press Play on a film, an episode or a channel, and it starts there.")
    else Column(Modifier.fillMaxWidth().clip(RoundedCornerShape(12.dp)).background(MaterialTheme.colorScheme.surface).padding(16.dp), Arrangement.spacedBy(8.dp), Alignment.CenterHorizontally) {
        Shown(playing.artwork, Modifier.height(200.dp).fillMaxWidth(), picture)
        Text(playing.title, style = MaterialTheme.typography.titleMedium, textAlign = TextAlign.Center)
        listOfNotNull(playing.line, playing.standing.removePrefix(" · ").ifEmpty { null }).joinToString(" · ").let { if (it.isNotEmpty()) Quiet(it) }
        playing.durationMs?.takeIf { it > 0 }?.let { Place(remote, it) }
        Row(Modifier.fillMaxWidth(), Arrangement.SpaceEvenly, Alignment.CenterVertically) {
            val moves = playing.durationMs != null
            if (moves) SideButton({ remote.skip(-10) }, Modifier.semantics { contentDescription = "Back 10 seconds" }) { Text("−10 s") }
            Button(remote::toggle) { Text(if (playing.paused) "Play" else "Pause") }
            if (moves) SideButton({ remote.skip(30) }, Modifier.semantics { contentDescription = "Forward 30 seconds" }) { Text("+30 s") }
        }
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            if (playing.next) SideButton(remote::next) { Text("Next") }
            SideButton(remote::stop) { Text("Stop") }
        }
    }
    SideButton(remote::leave, Modifier.fillMaxWidth()) { Text("Disconnect") }
}

/** Its time bar, which moves on between two answers. */
@Composable
private fun Place(remote: Remote, length: Long) = Column {
    var dragged by remember { mutableStateOf<Float?>(null) }
    val tick by produceState(0) { while (true) { delay(500); value++ } }
    val shown = dragged?.toLong() ?: tick.let { remote.place() }
    Slider(shown.toFloat(), { dragged = it }, Modifier.semantics { contentDescription = "Position" }, valueRange = 0f..length.toFloat(),
        onValueChangeFinished = { dragged?.let { remote.seek(it.toLong()) }; dragged = null })
    Row {
        Text(clockTime(shown), Modifier.weight(1f), style = MaterialTheme.typography.bodySmall)
        Text("−" + clockTime(length - shown), style = MaterialTheme.typography.bodySmall)
    }
}
