package org.parlour.phone

import ChipRow
import HOUR
import LocalMargin
import RadioPlayer
import airing
import android.text.format.DateFormat
import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.gestures.scrollBy
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.*
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.key.*
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.semantics.*
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.*
import guideDays
import kotlinx.coroutines.*
import label
import line
import millis
import parlour.api.*
import progress
import shownSpan
import toEdges
import wallClock
import within
import java.time.*
import java.time.format.DateTimeFormatter
import java.util.Date
import java.util.Locale

private val PANEL = Color(0xff171921)
private val RAISED = Color(0xff232733)
private val ON_NOW = Color(0xff4a3a20)
private val HOUR_WIDTH = 180.dp
private val NAME_WIDTH = if (isTv) 150.dp else 96.dp
private const val TIMES = "times"

/** "8:30 PM", in this device's zone and style. */
@Composable
private fun timeOfDay(millis: Long): String = DateFormat.getTimeFormat(LocalContext.current).format(Date(millis))

/** "8:30 PM – 9:00 PM" */
@Composable
internal fun hours(programme: Programme) = "${startTime(programme)} – ${timeOfDay(millis(programme.endsAt))}"

@Composable
internal fun startTime(programme: Programme) = timeOfDay(millis(programme.startsAt))

private fun midnight(day: Int) = LocalDate.now().plusDays(day.toLong()).atStartOfDay(ZoneId.systemDefault()).toInstant().toEpochMilli()

private fun dayName(at: Long, parts: String): String =
    DateTimeFormatter.ofPattern(DateFormat.getBestDateTimePattern(Locale.getDefault(), parts)).format(Instant.ofEpochMilli(at).atZone(ZoneId.systemDefault()))

/** A Live TV library: its channels, or its guide. */
@Stable
internal class LivePage(private val library: String) {
    var guide by mutableStateOf(false)
    var group by mutableStateOf<String?>(null)
    var channels by mutableStateOf<List<Channel>?>(null)
    /** The guide's channels, for [span]. */
    var grid by mutableStateOf<List<Channel>?>(null)
    var days by mutableStateOf(guideDays(null, ::midnight))
    var day by mutableIntStateOf(0)
    var span by mutableStateOf(shownSpan(days[0], wallClock()))
    val scroll = ScrollState(0)
    private var placed = false

    // The remote in the guide: where its blocks are, and the time it keeps going up and down.
    val spots = HashMap<String, FocusRequester>()
    var cursor = 0L
    var move: Job? = null

    val shown get() = (if (guide) grid else channels)?.filter { group == null || it.group == group }

    suspend fun load(api: Connection) {
        if (!guide) { channels = api.phone.channels(library); return }
        // Midnight may have passed since the page was opened.
        val now = wallClock()
        val shown = shownSpan(midnight(day)..midnight(day + 1), now)
        val answer = api.phone.guide(library, shown)
        days = guideDays(answer.lastEnd?.let(::millis), ::midnight)
        if (day > days.lastIndex) day = days.lastIndex
        span = shown
        grid = answer.channels
    }

    fun choose(day: Int) { if (day != this.day) { this.day = day; grid = null; placed = false } }

    /** Today opens a little before now, once. */
    suspend fun place(pixelsPerHour: Float) {
        if (placed) return
        placed = true
        withFrameNanos {}
        scroll.scrollTo(if (day == 0) ((wallClock() - HOUR / 6 - span.first).toFloat() / HOUR * pixelsPerHour).toInt().coerceAtLeast(0) else 0)
    }

    /** What a channel lists in [span], with the part of it that shows. */
    fun listed(channel: Channel) = channel.programmes.orEmpty().mapNotNull { one -> one.within(span)?.let { one to it } }
}

/** A programme, and the channel it is on. */
@Stable
internal class ProgrammePage(val channel: Channel, programme: Programme) {
    var programme by mutableStateOf(programme)
    var loaded by mutableStateOf(false)
}

@Stable
internal class RadioPage(private val library: String) {
    var stations by mutableStateOf<List<Station>?>(null)
    var group by mutableStateOf<String?>(null)
    suspend fun load(api: Connection) { stations = api.phone.stations(library) }
}

@Composable
internal fun Logo(api: Connection, url: String?, name: String, modifier: Modifier) {
    val image = artwork(api, url?.takeIf { it.startsWith("/api/v1/") }?.removePrefix("/api/v1/"))
    Box(modifier.clearAndSetSemantics {}.clip(RoundedCornerShape(6.dp)).background(Color(0xff0b0e14)), contentAlignment = Alignment.Center) {
        if (image != null) Image(image, null, Modifier.fillMaxSize().padding(3.dp), contentScale = ContentScale.Fit)
        else Text(name.take(1).uppercase(), color = MaterialTheme.colorScheme.onSurfaceVariant)
    }
}

/** Loads now and every [again] ms while its page is open. */
@Composable
private fun Loaded(vararg keys: Any?, again: Long, what: String, load: suspend () -> Unit) {
    var tries by remember { mutableIntStateOf(0) }
    var failed by remember { mutableStateOf(false) }
    LaunchedEffect(*keys, tries) {
        while (true) {
            try { load(); failed = false }
            catch (e: CancellationException) { throw e }
            catch (_: Exception) { failed = true }
            delay(again)
        }
    }
    if (failed) Retry("Could not load $what.") { tries++ }
}

@Composable
private fun Groups(groups: List<String>, chosen: String?, choose: (String?) -> Unit) {
    if (groups.size > 1) Picker(chosen ?: "All groups", "Group", listOf("All groups") + groups, groups.indexOf(chosen) + 1, filters = chosen != null) { choose(groups.getOrNull(it - 1)) }
}

/** Counts up while its page is open. */
@Composable
internal fun now(): State<Long> = produceState(wallClock()) { while (true) { delay(20_000); value = wallClock() } }

@Composable
internal fun Progress(programme: Programme, now: Long) =
    LinearProgressIndicator({ programme.progress(now) }, Modifier.fillMaxWidth().height(3.dp), drawStopIndicator = {})

@OptIn(ExperimentalFoundationApi::class, ExperimentalLayoutApi::class)
internal fun LazyListScope.live(api: Connection, from: Page, page: LivePage, scope: CoroutineScope, watch: (Channel) -> Unit, open: (Channel, Programme) -> Unit) {
    item(key = "views") { Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            FilterChip(!page.guide, { page.guide = false }, { Text("Channels") }, Modifier.align(Alignment.CenterVertically).remoteFocus(from.left == null && !page.guide))
            FilterChip(page.guide, { page.guide = true }, { Text("Guide") }, Modifier.align(Alignment.CenterVertically).remoteFocus(from.left == null && page.guide))
            Groups((if (page.guide) page.grid else page.channels).orEmpty().mapNotNull { it.group }.distinct().sorted(), page.group) { page.group = it }
        }
        if (page.guide) ChipRow {
            page.days.forEachIndexed { i, day ->
                FilterChip(page.day == i, { page.choose(i) }, { Text(if (i == 0) "Today" else if (i == 1) "Tomorrow" else dayName(day.first, "EEEdMMM")) }, Modifier.remoteFocus())
            }
        }
        Loaded(page, page.guide, page.day, again = if (page.guide) 300_000 else 60_000, what = if (page.guide) "the guide" else "the channels") { page.load(api) }
        if (page.shown == null) LinearProgressIndicator(Modifier.fillMaxWidth())
    } }
    val shown = page.shown ?: return
    if (shown.isEmpty()) { item { Text("No channels yet.") }; return }
    val tune = { channel: Channel -> from.left = channel.id; watch(channel) }
    if (page.guide) {
        stickyHeader(key = TIMES) { Times(page) }
        items(shown, key = { it.id }) { GuideRow(api, from, page, it, scope, tune) { on -> from.left = "${it.id}/${on.id}"; open(it, on) } }
    } else items(shown, key = { it.id }) { ChannelCard(api, from, it, tune) { on -> from.left = it.id; open(it, on) } }
}

@Composable
private fun ChannelCard(api: Connection, from: Page, channel: Channel, watch: (Channel) -> Unit, open: (Programme) -> Unit) {
    val now by now()
    // One stop for the remote; the guide opens the programmes.
    val card = Modifier.fillMaxWidth().clip(RoundedCornerShape(10.dp)).background(PANEL)
    fun Modifier.about(programme: Programme) = if (isTv) this else clickable { open(programme) }
    Column(if (isTv) card.remoteFocus(from.left == channel.id).clickable { watch(channel) }.padding(6.dp) else card.padding(6.dp)) {
        ChannelLine(api, channel, if (isTv) Modifier else Modifier.clickable(onClickLabel = "Watch") { watch(channel) })
        val on = channel.now
        if (on != null) Column(Modifier.fillMaxWidth().about(on).padding(6.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
            Text(on.title, maxLines = 2, overflow = TextOverflow.Ellipsis)
            Quiet(hours(on))
            Progress(on, now)
        } else Box(Modifier.padding(6.dp)) { Quiet(if (channel.hasGuide == true) "Nothing listed now" else "No guide information") }
        channel.next?.let { next -> Box(Modifier.fillMaxWidth().about(next).padding(6.dp)) { Quiet("Next · ${startTime(next)} · ${next.title}") } }
    }
}

@Composable
private fun ChannelLine(api: Connection, channel: Channel, modifier: Modifier) =
    Row(Modifier.fillMaxWidth().then(modifier).padding(6.dp), Arrangement.spacedBy(12.dp), Alignment.CenterVertically) {
        Logo(api, channel.logoUrl, channel.name, Modifier.size(56.dp, 38.dp))
        Text(channel.label, Modifier.weight(1f), style = MaterialTheme.typography.titleMedium, maxLines = 2, overflow = TextOverflow.Ellipsis)
        Text("▶", Modifier.clearAndSetSemantics {}, color = MaterialTheme.colorScheme.primary)
    }

private fun LivePage.at(time: Long): Dp = HOUR_WIDTH * ((time - span.first).toFloat() / HOUR)
private val LivePage.width get() = at(span.last)

/** Keeps words in sight when the block they start, from [left] on, is partly scrolled away. */
private fun Modifier.inSight(page: LivePage, left: Dp, width: Dp) =
    offset { IntOffset((page.scroll.value - left.roundToPx()).coerceIn(0, (width - 48.dp).roundToPx().coerceAtLeast(0)), 0) }

@Composable
private fun Times(page: LivePage) {
    val hour = with(LocalDensity.current) { HOUR_WIDTH.toPx() }
    LaunchedEffect(page.grid) { page.place(hour) }
    val now by now()
    val half = HOUR / 2
    Row(Modifier.toEdges().background(MaterialTheme.colorScheme.background).padding(start = LocalMargin.current).height(28.dp)) {
        Spacer(Modifier.width(NAME_WIDTH))
        // The rows scroll it: on a TV it would otherwise be a stop for the remote.
        Box(Modifier.weight(1f).horizontalScroll(page.scroll, enabled = !isTv)) { Box(Modifier.width(page.width).fillMaxHeight()) {
            for (time in (page.span.first + half - 1) / half * half until page.span.last step half)
                Box(Modifier.offset(x = page.at(time))) { Quiet(timeOfDay(time)) }
            if (now in page.span) Box(Modifier.offset(x = page.at(now)).align(Alignment.BottomStart).size(2.dp, 8.dp).background(MaterialTheme.colorScheme.primary))
        } }
    }
}

/** One place in the guide the remote can be. Blocks differ so much in width
 *  that Android's own search would skip rows, so up and down go to what the
 *  next channel lists at the same time. */
@Composable
private fun Modifier.spot(from: Page, page: LivePage, channel: Channel, programme: Pair<Programme, LongRange>?, scope: CoroutineScope): Modifier {
    if (!isTv) return this
    val id = channel.id + (programme?.let { "/" + it.first.id } ?: "")
    val spot = remember { FocusRequester() }
    DisposableEffect(id) { page.spots[id] = spot; onDispose { if (page.spots[id] === spot) page.spots.remove(id) } }
    return focusRequester(spot).onFocusChanged {
        val part = programme?.second
        // Reached sideways: its own time is the one to keep.
        if (it.isFocused && part != null && page.move?.isActive != true && page.cursor !in part) page.cursor = wallClock().takeIf { now -> now in part } ?: part.first
    }.onPreviewKeyEvent {
        val by = when (it.key) { Key.DirectionUp -> -1; Key.DirectionDown -> 1; else -> return@onPreviewKeyEvent false }
        val rows = page.shown.orEmpty()
        val to = rows.getOrNull(rows.indexOfFirst { one -> one.id == channel.id } + by) ?: return@onPreviewKeyEvent false
        if (it.type == KeyEventType.KeyDown && page.move?.isActive != true) page.move = scope.launch { from.goTo(page, channel, to, by, programme != null) }
        true
    }.remoteFocus(from.left == id)
}

private suspend fun Page.goTo(page: LivePage, here: Channel, to: Channel, by: Int, programmes: Boolean) {
    val target = page.listed(to).takeIf { programmes }?.minByOrNull { (_, part) ->
        if (page.cursor >= part.first && page.cursor < part.last) 0 else minOf(kotlin.math.abs(page.cursor - part.first), kotlin.math.abs(page.cursor - part.last)) + 1 }
    val info = scroll.layoutInfo
    val times = info.visibleItemsInfo.firstOrNull { it.key == TIMES }?.size ?: 0
    val row = info.visibleItemsInfo.firstOrNull { it.key == to.id }
    // The hours stay at the top, over whatever scrolls under them.
    if (row == null) info.visibleItemsInfo.firstOrNull { it.key == here.id }?.let { scroll.scrollToItem(it.index + by, -times) }
    else if (row.offset < times) scroll.scrollBy((row.offset - times).toFloat())
    val id = to.id + (target?.let { "/" + it.first.id } ?: "")
    for (frame in 0 until 10) { if (id in page.spots) break; withFrameNanos {} }
    page.spots[id]?.requestFocus()
}

@Composable
private fun GuideRow(api: Connection, from: Page, page: LivePage, channel: Channel, scope: CoroutineScope, watch: (Channel) -> Unit, open: (Programme) -> Unit) =
    Row(Modifier.toEdges().padding(start = LocalMargin.current).height(62.dp)) {
        val now by now()
        Column(Modifier.width(NAME_WIDTH).fillMaxHeight().spot(from, page, channel, null, scope).clickable(onClickLabel = "Watch") { watch(channel) }.padding(horizontal = if (isTv) 6.dp else 0.dp),
            verticalArrangement = Arrangement.Center) {
            Logo(api, channel.logoUrl, channel.name, Modifier.size(48.dp, 26.dp))
            Text(channel.label, style = MaterialTheme.typography.bodySmall, maxLines = 2, overflow = TextOverflow.Ellipsis)
        }
        Box(Modifier.weight(1f).horizontalScroll(page.scroll)) { Box(Modifier.width(page.width).fillMaxHeight()) {
            val listed = page.listed(channel)
            if (listed.isEmpty()) Box(Modifier.fillMaxHeight().inSight(page, 0.dp, page.width).padding(start = 8.dp), contentAlignment = Alignment.CenterStart) {
                Quiet(if (channel.hasGuide == true) "Nothing listed" else "No guide information")
            }
            listed.forEach { one -> key(one.first.id) {
                val (programme, part) = one
                val left = page.at(part.first)
                val width = page.at(part.last) - left
                Column(Modifier.offset(x = left).width(width).fillMaxHeight().padding(end = 2.dp)
                    .clip(RoundedCornerShape(6.dp)).background(if (programme.airing(now)) ON_NOW else RAISED)
                    .spot(from, page, channel, one, scope).clickable { open(programme) }.inSight(page, left, width).padding(horizontal = 8.dp, vertical = 6.dp)) {
                    Text(programme.title, style = MaterialTheme.typography.bodyMedium, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    Quiet(hours(programme), 1)
                }
            } }
            if (now in page.span) Box(Modifier.offset(x = page.at(now)).width(2.dp).fillMaxHeight().background(MaterialTheme.colorScheme.primary.copy(alpha = 0.4f)))
        } }
    }

internal fun LazyListScope.programme(api: Connection, page: ProgrammePage, watch: (Channel) -> Unit) = item(key = "programme") {
    val programme = page.programme
    val now by now()
    LaunchedEffect(page) {
        if (!page.loaded) try { page.programme = api.phone.programme(programme.id) }
        catch (e: CancellationException) { throw e }
        catch (_: Exception) { /* The guide moved on; what it said still shows. */ }
        page.loaded = true
    }
    Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
        artwork(api, programme.iconUrl?.takeIf { it.startsWith("/api/v1/") }?.removePrefix("/api/v1/"))
            ?.let { Image(it, null, Modifier.fillMaxWidth().heightIn(max = if (isTv) 140.dp else 220.dp).clip(RoundedCornerShape(10.dp)), contentScale = ContentScale.Fit) }
        Text(programme.title, style = MaterialTheme.typography.headlineSmall)
        listOfNotNull(programme.episode, programme.subtitle).joinToString(" · ").takeIf { it.isNotEmpty() }?.let { Text(it) }
        val on = programme.airing(now)
        Quiet("${page.channel.label} · ${dayName(millis(programme.startsAt), "EEEEdMMMM")} · ${hours(programme)}")
        if (on) { Text("On now", color = MaterialTheme.colorScheme.primary); Progress(programme, now) }
        if (!programme.categories.isNullOrEmpty()) Quiet(programme.categories.joinToString(" · "))
        // Above the description, so a long one can't push it off a TV.
        Button({ watch(page.channel) }, Modifier.fillMaxWidth().remoteFocus(true)) { Text(if (on) "Watch" else "Watch ${page.channel.label} now") }
        if (page.loaded) Text(programme.description?.takeIf { it.isNotBlank() } ?: "No description in the guide.", if (isTv) Modifier.fillMaxWidth().remoteStop() else Modifier)
    }
}

internal fun LazyListScope.radio(api: Connection, from: Page, page: RadioPage, playing: RadioPlayer?, listen: (Station) -> Unit, change: (suspend () -> Unit) -> Unit) {
    item(key = "stations") { Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Loaded(page, again = 60_000, what = "the stations") { page.load(api) }
        if (page.stations == null) LinearProgressIndicator(Modifier.fillMaxWidth())
        Groups(page.stations.orEmpty().mapNotNull { it.group }.distinct().sorted(), page.group) { page.group = it }
    } }
    val shown = page.stations?.filter { page.group == null || it.group == page.group } ?: return
    if (shown.isEmpty()) { item { Text("No stations yet.") }; return }
    val starred = shown.filter { it.favourite == true }
    fun list(title: String, stations: List<Station>, first: Boolean) {
        item(key = title) { Text(title, style = MaterialTheme.typography.titleLarge) }
        itemsIndexed(stations, key = { _, it -> "$title ${it.id}" }) { i, station ->
            val focus = LocalFocusManager.current
            val start = first && i == 0 && from.left == null
            Row(verticalAlignment = Alignment.CenterVertically) {
                StationLine(api, station, playing?.takeIf { it.station.id == station.id }, Modifier.weight(1f).remoteFocus(start), listen)
                // Only once: a new favourite at the top shouldn't pull the remote there.
                if (start) LaunchedEffect(Unit) { from.left = "started" }
                val on = station.favourite == true
                TextButton({
                    // This row goes away, so the remote moves on first.
                    if (isTv && title == FAVOURITES) focus.moveFocus(FocusDirection.Down)
                    change {
                        api.phone.star(station.id, !on)
                        page.stations = page.stations?.map { if (it.id == station.id) it.copy(favourite = !on) else it }
                    }
                }, Modifier.remoteFocus().semantics { contentDescription = "Favourite ${station.name}"; stateDescription = if (on) "On" else "Off" }) {
                    Text(if (on) "★" else "☆", style = MaterialTheme.typography.titleLarge)
                }
            }
        }
    }
    if (starred.isNotEmpty()) list(FAVOURITES, starred, true)
    list("All stations", shown, starred.isEmpty())
}

private const val FAVOURITES = "Favourites"

@Composable
private fun StationLine(api: Connection, station: Station, player: RadioPlayer?, modifier: Modifier, listen: (Station) -> Unit) =
    Row(modifier.clickable(onClickLabel = "Listen") { listen(station) }.padding(vertical = 4.dp, horizontal = if (isTv) 6.dp else 0.dp),
        horizontalArrangement = Arrangement.spacedBy(12.dp), verticalAlignment = Alignment.CenterVertically) {
        Logo(api, station.logoUrl, station.name, Modifier.size(48.dp))
        Column(Modifier.weight(1f)) {
            Text(listOfNotNull(station.number, station.name).joinToString(" "), maxLines = 2, overflow = TextOverflow.Ellipsis,
                color = if (player?.playing == true) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurface)
            ((if (player != null) player.title else station.nowPlaying.line)?.let { "♪ $it" } ?: station.group)?.let { Quiet(it) }
        }
    }

/** Channels and stations that a search found. */
internal fun LazyListScope.liveFound(api: Connection, page: Page, results: Browse, watch: (Channel) -> Unit, listen: (Station) -> Unit) {
    val channels = results.channels.orEmpty()
    if (channels.isNotEmpty()) item { Text("Channels", style = MaterialTheme.typography.titleLarge) }
    items(channels, key = { "channel ${it.id}" }) { channel ->
        ChannelLine(api, channel, Modifier.remoteFocus(page.left == channel.id).clickable(onClickLabel = "Watch") { page.left = channel.id; watch(channel) })
    }
    val stations = results.stations.orEmpty()
    if (stations.isNotEmpty()) item { Text("Radio stations", style = MaterialTheme.typography.titleLarge) }
    items(stations, key = { "station ${it.id}" }) { StationLine(api, it, null, Modifier.fillMaxWidth().remoteFocus(), listen) }
}
