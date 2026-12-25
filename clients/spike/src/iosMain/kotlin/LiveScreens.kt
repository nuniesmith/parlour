import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.delay
import parlour.api.*
import platform.Foundation.*

private val PANEL = Color(0xff171921)
private val RAISED = Color(0xff232733)
private val ON_NOW = Color(0xff4a3a20)
private val HOUR_WIDTH = 180.dp
private val NAME_WIDTH = 96.dp

private fun date(millis: Long) = NSDate.dateWithTimeIntervalSince1970(millis / 1000.0)

/** "8:30 PM", in this phone's zone and style. */
private fun timeOfDay(millis: Long) = NSDateFormatter.localizedStringFromDate(date(millis), NSDateFormatterNoStyle, NSDateFormatterShortStyle)

/** "8:30 PM – 9:00 PM" */
fun hours(programme: Programme) = "${timeOfDay(millis(programme.startsAt))} – ${timeOfDay(millis(programme.endsAt))}"
fun startTime(programme: Programme) = timeOfDay(millis(programme.startsAt))

private fun midnight(day: Int): Long {
    val calendar = NSCalendar.currentCalendar
    val then = calendar.dateByAddingUnit(NSCalendarUnitDay, day.toLong(), calendar.startOfDayForDate(NSDate()), 0u)!!
    return (then.timeIntervalSince1970 * 1000).toLong()
}

private fun dayName(at: Long, template: String) = NSDateFormatter().apply { setLocalizedDateFormatFromTemplate(template) }.stringFromDate(date(at))

/** A Live TV library: its channels, or its guide. */
internal class LivePage(private val library: String) {
    var guide by mutableStateOf(false)
    var group by mutableStateOf<String?>(null)
    var channels by mutableStateOf<List<Channel>?>(null)
    /** The guide's channels, for [span]. */
    var grid by mutableStateOf<List<Channel>?>(null)
    var days by mutableStateOf(guideDays(null, ::midnight))
    var day by mutableStateOf(0)
    var span by mutableStateOf(shownSpan(days[0], wallClock()))
    val scroll = ScrollState(0)
    private var placed = false

    suspend fun load(api: Phone) {
        if (!guide) { channels = api.channels(library); return }
        // Midnight may have passed since the page was opened.
        val now = wallClock()
        val shown = shownSpan(midnight(day)..midnight(day + 1), now)
        val answer = api.guide(library, shown)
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
}

/** A programme, and the channel it is on. */
internal class ProgrammePage(val channel: Channel, programme: Programme) {
    var programme by mutableStateOf(programme)
    var loaded by mutableStateOf(false)
}

internal class RadioPage(private val library: String) {
    var stations by mutableStateOf<List<Station>?>(null)
    var group by mutableStateOf<String?>(null)
    suspend fun load(api: Phone) { stations = api.stations(library) }
}

@Composable
private fun Logo(api: Phone, url: String?, name: String, modifier: Modifier) {
    val image by artwork("logo", url, 240, api::picture)
    Box(modifier.clearAndSetSemantics {}.clip(RoundedCornerShape(6.dp)).background(Color(0xff0b0e14)), contentAlignment = Alignment.Center) {
        val logo = image
        if (logo != null) Image(logo, null, Modifier.fillMaxSize().padding(3.dp), contentScale = ContentScale.Fit)
        else Text(name.take(1).uppercase(), color = MaterialTheme.colorScheme.onSurfaceVariant)
    }
}

/** Home's On now row (D164). */
internal fun LazyListScope.onNow(api: Phone, channels: List<Channel>, enabled: Boolean, watch: (Channel) -> Unit) {
    if (channels.isNotEmpty()) item(key = "on_now") { Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
        Text(RAIL_LABELS.getValue("on_now"), style = MaterialTheme.typography.titleLarge)
        LazyRow(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
            items(channels, key = { it.id }) { channel ->
                Column(Modifier.width(180.dp).clickable(enabled = enabled, onClickLabel = "Watch") { watch(channel) }) {
                    OnNowTile(channel) { Logo(api, channel.logoUrl, channel.name, it) }
                }
            }
        }
    } }
}

/** Loads now and every [again] ms while its page is open. */
@Composable
private fun Loaded(vararg keys: Any?, again: Long, what: String, load: suspend () -> Unit) {
    var tries by remember { mutableStateOf(0) }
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
    if (groups.size > 1) Picker(chosen ?: "All groups", listOf("All groups" to { choose(null) }) + groups.map { it to { choose(it) } }, spoken = "Group: ${chosen ?: "all"}")
}

/** Counts up while its page is open. */
@Composable
private fun now(): State<Long> = produceState(wallClock()) { while (true) { delay(20_000); value = wallClock() } }

@Composable
private fun Progress(programme: Programme, now: Long) =
    LinearProgressIndicator({ programme.progress(now) }, Modifier.fillMaxWidth().height(3.dp), drawStopIndicator = {})

@OptIn(ExperimentalFoundationApi::class)
internal fun LazyListScope.live(api: Phone, page: LivePage, enabled: Boolean, watch: (Channel) -> Unit, open: (Channel, Programme) -> Unit) {
    item(key = "views") { Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
            FilterChip(!page.guide, { page.guide = false }, { Text("Channels") })
            FilterChip(page.guide, { page.guide = true }, { Text("Guide") })
            Groups((if (page.guide) page.grid else page.channels).orEmpty().mapNotNull { it.group }.distinct().sorted(), page.group) { page.group = it }
        }
        if (page.guide) Row(Modifier.horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            page.days.forEachIndexed { i, day ->
                FilterChip(page.day == i, { page.choose(i) }, { Text(if (i == 0) "Today" else if (i == 1) "Tomorrow" else dayName(day.first, "EEEdMMM")) })
            }
        }
        Loaded(page, page.guide, page.day, again = if (page.guide) 300_000 else 60_000, what = if (page.guide) "the guide" else "the channels") { page.load(api) }
        if ((if (page.guide) page.grid else page.channels) == null) LinearProgressIndicator(Modifier.fillMaxWidth())
    } }
    val shown = (if (page.guide) page.grid else page.channels)?.filter { page.group == null || it.group == page.group } ?: return
    if (shown.isEmpty()) { item { Text("No channels yet.") }; return }
    if (page.guide) {
        stickyHeader(key = "times") { Times(page) }
        items(shown, key = { it.id }) { GuideRow(api, page, it, enabled, watch, open) }
    } else items(shown, key = { it.id }) { ChannelCard(api, it, enabled, watch, open) }
}

@Composable
private fun ChannelCard(api: Phone, channel: Channel, enabled: Boolean, watch: (Channel) -> Unit, open: (Channel, Programme) -> Unit) =
    Column(Modifier.fillMaxWidth().clip(RoundedCornerShape(10.dp)).background(PANEL).padding(6.dp)) {
        val now by now()
        ChannelLine(api, channel, enabled, watch)
        val on = channel.now
        if (on != null) Column(Modifier.fillMaxWidth().clickable(enabled = enabled) { open(channel, on) }.padding(6.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
            Text(on.title, maxLines = 2, overflow = TextOverflow.Ellipsis)
            Quiet(hours(on))
            Progress(on, now)
        } else Box(Modifier.padding(6.dp)) { Quiet(if (channel.hasGuide == true) "Nothing listed now" else "No guide information") }
        channel.next?.let { next -> Box(Modifier.fillMaxWidth().clickable(enabled = enabled) { open(channel, next) }.padding(6.dp)) {
            Quiet("Next · ${startTime(next)} · ${next.title}")
        } }
    }

/** A channel to tap and watch. */
@Composable
private fun ChannelLine(api: Phone, channel: Channel, enabled: Boolean, watch: (Channel) -> Unit) =
    Row(Modifier.fillMaxWidth().clickable(enabled = enabled, onClickLabel = "Watch") { watch(channel) }.padding(6.dp),
        horizontalArrangement = Arrangement.spacedBy(12.dp), verticalAlignment = Alignment.CenterVertically) {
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
    Row(Modifier.fillMaxWidth().background(MaterialTheme.colorScheme.background).height(28.dp)) {
        Spacer(Modifier.width(NAME_WIDTH))
        Box(Modifier.weight(1f).horizontalScroll(page.scroll)) { Box(Modifier.width(page.width).fillMaxHeight()) {
            for (time in (page.span.first + half - 1) / half * half until page.span.last step half)
                Box(Modifier.offset(x = page.at(time))) { Quiet(timeOfDay(time)) }
            if (now in page.span) Box(Modifier.offset(x = page.at(now)).align(Alignment.BottomStart).size(2.dp, 8.dp).background(MaterialTheme.colorScheme.primary))
        } }
    }
}

@Composable
private fun GuideRow(api: Phone, page: LivePage, channel: Channel, enabled: Boolean, watch: (Channel) -> Unit, open: (Channel, Programme) -> Unit) =
    Row(Modifier.fillMaxWidth().height(62.dp)) {
        val now by now()
        Column(Modifier.width(NAME_WIDTH).fillMaxHeight().clickable(enabled = enabled, onClickLabel = "Watch") { watch(channel) }.padding(end = 8.dp),
            verticalArrangement = Arrangement.Center) {
            Logo(api, channel.logoUrl, channel.name, Modifier.size(48.dp, 26.dp))
            Text(channel.label, style = MaterialTheme.typography.bodySmall, maxLines = 2, overflow = TextOverflow.Ellipsis)
        }
        Box(Modifier.weight(1f).horizontalScroll(page.scroll)) { Box(Modifier.width(page.width).fillMaxHeight()) {
            val listed = channel.programmes.orEmpty().mapNotNull { one -> one.within(page.span)?.let { one to it } }
            if (listed.isEmpty()) Box(Modifier.fillMaxHeight().inSight(page, 0.dp, page.width), contentAlignment = Alignment.CenterStart) {
                Quiet(if (channel.hasGuide == true) "Nothing listed" else "No guide information")
            }
            listed.forEach { (programme, shown) -> key(programme.id) {
                val left = page.at(shown.first)
                val width = page.at(shown.last) - left
                Column(Modifier.offset(x = left).width(width).fillMaxHeight().padding(end = 2.dp)
                    .clip(RoundedCornerShape(6.dp)).background(if (programme.airing(now)) ON_NOW else RAISED)
                    .clickable(enabled = enabled) { open(channel, programme) }.inSight(page, left, width).padding(horizontal = 8.dp, vertical = 6.dp)) {
                    Text(programme.title, style = MaterialTheme.typography.bodyMedium, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    Text(hours(programme), style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1, overflow = TextOverflow.Ellipsis)
                }
            } }
            if (now in page.span) Box(Modifier.offset(x = page.at(now)).width(2.dp).fillMaxHeight().background(MaterialTheme.colorScheme.primary.copy(alpha = 0.4f)))
        } }
    }

internal fun LazyListScope.programme(api: Phone, page: ProgrammePage, enabled: Boolean, watch: (Channel) -> Unit) = item(key = "programme") {
    val programme = page.programme
    val now by now()
    LaunchedEffect(page) {
        if (!page.loaded) try { page.programme = api.programme(programme.id) }
        catch (e: CancellationException) { throw e }
        catch (_: Exception) { /* The guide moved on; what it said still shows. */ }
        page.loaded = true
    }
    Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
        val icon by artwork("programme", programme.iconUrl, 900, api::picture)
        icon?.let { Image(it, null, Modifier.fillMaxWidth().heightIn(max = 220.dp).clip(RoundedCornerShape(10.dp)), contentScale = ContentScale.Fit) }
        Text(programme.title, style = MaterialTheme.typography.headlineSmall)
        listOfNotNull(programme.episode, programme.subtitle).joinToString(" · ").takeIf { it.isNotEmpty() }?.let { Text(it) }
        val on = programme.airing(now)
        Quiet("${page.channel.label} · ${dayName(millis(programme.startsAt), "EEEEdMMMM")} · ${hours(programme)}")
        if (on) { Text("On now", color = MaterialTheme.colorScheme.primary); Progress(programme, now) }
        if (!programme.categories.isNullOrEmpty()) Quiet(programme.categories.joinToString(" · "))
        if (page.loaded) Text(programme.description?.takeIf { it.isNotBlank() } ?: "No description in the guide.")
        Button({ watch(page.channel) }, Modifier.fillMaxWidth(), enabled = enabled) { Text(if (on) "Watch" else "Watch ${page.channel.label} now") }
    }
}

internal fun LazyListScope.radio(api: Phone, page: RadioPage, playing: RadioPlayer?, enabled: Boolean, listen: (Station) -> Unit, change: (suspend () -> Unit) -> Unit) {
    item(key = "stations") { Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Loaded(page, again = 60_000, what = "the stations") { page.load(api) }
        if (page.stations == null) LinearProgressIndicator(Modifier.fillMaxWidth())
        Groups(page.stations.orEmpty().mapNotNull { it.group }.distinct().sorted(), page.group) { page.group = it }
    } }
    val shown = page.stations?.filter { page.group == null || it.group == page.group } ?: return
    if (shown.isEmpty()) { item { Text("No stations yet.") }; return }
    val starred = shown.filter { it.favourite == true }
    fun list(title: String, stations: List<Station>) {
        item(key = title) { Text(title, style = MaterialTheme.typography.titleLarge) }
        items(stations, key = { "$title ${it.id}" }) { station ->
            Row(verticalAlignment = Alignment.CenterVertically) {
                StationLine(api, station, playing?.takeIf { it.station.id == station.id }, enabled, Modifier.weight(1f), listen)
                val on = station.favourite == true
                TextButton({ change {
                    api.star(station.id, !on)
                    page.stations = page.stations?.map { if (it.id == station.id) it.copy(favourite = !on) else it }
                } }, Modifier.semantics { contentDescription = "Favourite ${station.name}"; stateDescription = if (on) "On" else "Off" }, enabled = enabled) {
                    Text(if (on) "★" else "☆", style = MaterialTheme.typography.titleLarge)
                }
            }
        }
    }
    if (starred.isNotEmpty()) list("Favourites", starred)
    list("All stations", shown)
}

@Composable
private fun StationLine(api: Phone, station: Station, player: RadioPlayer?, enabled: Boolean, modifier: Modifier, listen: (Station) -> Unit) =
    Row(modifier.clickable(enabled = enabled, onClickLabel = "Listen") { listen(station) }.padding(vertical = 4.dp),
        horizontalArrangement = Arrangement.spacedBy(12.dp), verticalAlignment = Alignment.CenterVertically) {
        Logo(api, station.logoUrl, station.name, Modifier.size(48.dp))
        Column(Modifier.weight(1f)) {
            Text(listOfNotNull(station.number, station.name).joinToString(" "), maxLines = 2, overflow = TextOverflow.Ellipsis,
                color = if (player?.playing == true) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurface)
            ((if (player != null) player.title else station.nowPlaying.line)?.let { "♪ $it" } ?: station.group)?.let { Quiet(it) }
        }
    }

/** Channels and stations that a search found. */
internal fun LazyListScope.liveFound(api: Phone, results: Browse, enabled: Boolean, watch: (Channel) -> Unit, listen: (Station) -> Unit) {
    val channels = results.channels.orEmpty()
    if (channels.isNotEmpty()) item { Text("Channels", style = MaterialTheme.typography.titleLarge) }
    items(channels, key = { "channel ${it.id}" }) { ChannelLine(api, it, enabled, watch) }
    val stations = results.stations.orEmpty()
    if (stations.isNotEmpty()) item { Text("Radio stations", style = MaterialTheme.typography.titleLarge) }
    items(stations, key = { "station ${it.id}" }) { StationLine(api, it, null, enabled, Modifier.fillMaxWidth(), listen) }
}

/** Always in reach while a station is loaded. */
@Composable
internal fun MiniRadio(api: Phone, player: RadioPlayer, close: () -> Unit) = MiniBar(
    { Logo(api, player.station.logoUrl, player.station.name, Modifier.size(44.dp)) }, player.station.name,
    if (player.tuning) "Tuning…" else player.problem ?: if (!player.playing) "Stopped" else player.title?.let { "♪ $it" } ?: "Live",
    if (player.playing || player.tuning) "Stop" else if (player.problem != null) "Try again" else "Play", player::toggle, close = close, wrong = player.problem != null)
