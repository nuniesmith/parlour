import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectVerticalDragGestures
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.interaction.DragInteraction
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.*
import androidx.compose.material3.pulltorefresh.PullToRefreshDefaults
import androidx.compose.material3.pulltorefresh.pullToRefresh
import androidx.compose.material3.pulltorefresh.rememberPullToRefreshState
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.graphics.vector.addPathNodes
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.layout
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.constrainWidth
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LifecycleStartEffect
import androidx.lifecycle.compose.LocalLifecycleOwner
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.first
import parlour.api.Browse
import parlour.api.Channel
import parlour.api.Library
import parlour.api.Video
import parlour.api.Viewer

/** The web's colours (`web/src/app.css`). Material's own would make chosen chips, menus and dialogs purple. */
internal val parlourColors = darkColorScheme(primary = Color(0xffe0a458), onPrimary = Color(0xff1a1206), secondaryContainer = Color(0xff4a3a22), onSecondaryContainer = Color(0xfff6dcb4),
    background = Color(0xff0b0e14), onBackground = Color(0xffe8ebf2), surface = Color(0xff171c2a), onSurface = Color(0xffe8ebf2), surfaceVariant = Color(0xff262d40),
    onSurfaceVariant = Color(0xff9aa3b5), outline = Color(0xff4a5470), outlineVariant = Color(0xff262d40), error = Color(0xffff8a80),
    surfaceContainer = Color(0xff1f2536), surfaceContainerHigh = Color(0xff1f2536), surfaceContainerHighest = Color(0xff262d40))

/** Headings heavier and smaller than Material's, so a phone's rows sit closer. */
internal val parlourType = Typography().run { copy(headlineLarge = headlineLarge.copy(fontSize = 28.sp, lineHeight = 34.sp, fontWeight = FontWeight.Bold),
    headlineMedium = headlineMedium.copy(fontSize = 26.sp, lineHeight = 32.sp, fontWeight = FontWeight.Bold), headlineSmall = headlineSmall.copy(fontSize = 24.sp, lineHeight = 30.sp, fontWeight = FontWeight.Bold),
    titleLarge = titleLarge.copy(fontSize = 20.sp, lineHeight = 26.sp, fontWeight = FontWeight.SemiBold)) }

/** Text fields and menus are as round as on the web. */
internal val parlourShapes = Shapes(extraSmall = RoundedCornerShape(8.dp))

/** Parlour's own line icons, on a 24 by 24 grid. The web has the same ones in `web/src/lib/icons.ts`. */
private fun icon(path: String, turned: Float = 0f) = ImageVector.Builder(defaultWidth = 24.dp, defaultHeight = 24.dp, viewportWidth = 24f, viewportHeight = 24f)
    .addGroup(rotate = turned, pivotX = 12f, pivotY = 12f).addPath(addPathNodes(path), stroke = SolidColor(Color.White), strokeLineWidth = 1.8f, strokeLineCap = StrokeCap.Round, strokeLineJoin = StrokeJoin.Round).clearGroup().build()

internal object Icons {
    val home = icon("M4 11 L12 4 L20 11 V20 H14.5 V14 H9.5 V20 H4 Z")
    val search = icon("M4.5 10.5 A6 6 0 1 0 16.5 10.5 A6 6 0 1 0 4.5 10.5 M15 15 L20 20")
    val tv = icon("M3.5 7.5 H20.5 V19 H3.5 Z M8 3.5 L12 7.5 L16 3.5")
    val screen = icon("M3 5 H21 V16.5 H3 Z M8.5 20 H15.5 M10.3 8 L14.8 10.75 L10.3 13.5 Z")
    val download = icon("M12 4 V15 M7.5 10.5 L12 15 L16.5 10.5 M4.5 19.5 H19.5")
    val settings = icon("M4 7 H11 M15 7 H20 M11 7 A2 2 0 1 0 15 7 A2 2 0 1 0 11 7 M4 17 H7 M11 17 H20 M7 17 A2 2 0 1 0 11 17 A2 2 0 1 0 7 17")
    val film = icon("M4 5 H20 V19 H4 Z M8 5 V19 M16 5 V19 M4 12 H20")
    val book = icon("M12 6.5 C9.5 4.8 6.5 4.6 3.5 5.2 V18.4 C6.5 17.8 9.5 18 12 19.7 C14.5 18 17.5 17.8 20.5 18.4 V5.2 C17.5 4.6 14.5 4.8 12 6.5 V19.7")
    val microphone = icon("M9 6.5 A3 3 0 0 1 15 6.5 V11 A3 3 0 0 1 9 11 Z M5.5 11 A6.5 6.5 0 0 0 18.5 11 M12 17.5 V20.5")
    val note = icon("M9 17 V5.5 L19 3.5 V15 M4 17 A2.5 2.5 0 1 0 9 17 A2.5 2.5 0 1 0 4 17 M14 15 A2.5 2.5 0 1 0 19 15 A2.5 2.5 0 1 0 14 15")
    val radio = icon("M4 9 H20 V20 H4 Z M6 9 L17 4 M7 14.5 A2 2 0 1 0 11 14.5 A2 2 0 1 0 7 14.5 M14 13 H17 M14 16 H17")
    val play = icon("M7 4.5 L19 12 L7 19.5 Z")
    val captions = icon("M3.5 5.5 H20.5 V18.5 H3.5 Z M7 14.5 H12 M15 14.5 H17 M7 11 H9 M12 11 H17")
    val person = icon("M8 8 A4 4 0 1 0 16 8 A4 4 0 1 0 8 8 M4.5 20 C5 16 8 14.5 12 14.5 C16 14.5 19 16 19.5 20")
    val people = icon("M5.5 8.5 A3.5 3.5 0 1 0 12.5 8.5 A3.5 3.5 0 1 0 5.5 8.5 M2.5 19.5 C3 16 5.5 14.5 9 14.5 C12.5 14.5 15 16 15.5 19.5 M15.5 5.3 A3.5 3.5 0 0 1 15.5 11.7 M18 14.8 C20 15.5 21.2 17 21.5 19.5")
    val chart = icon("M4 20 H20 M7 16 V11 M12 16 V5 M17 16 V8")
    val inbox = icon("M4 13 L6.5 5 H17.5 L20 13 V19 H4 Z M4 13 H9 L10.5 15.5 H13.5 L15 13 H20")
    val dashboard = icon("M4 4 H10.5 V12 H4 Z M13.5 4 H20 V8.5 H13.5 Z M13.5 12 H20 V20 H13.5 Z M4 15.5 H10.5 V20 H4 Z")
    val folder = icon("M3.5 6 H10 L12 8.5 H20.5 V19 H3.5 Z")
    val signal = icon("M12 18.5 V18.6 M8.5 15 A5 5 0 0 1 15.5 15 M5.5 11.5 A9.2 9.2 0 0 1 18.5 11.5 M2.5 8 A13.5 13.5 0 0 1 21.5 8")
    val link = icon("M10 14 L14 10 M8 11 L5.5 13.5 A3.5 3.5 0 0 0 10.5 18.5 L13 16 M11 8 L13.5 5.5 A3.5 3.5 0 0 1 18.5 10.5 L16 13")
    val tag = icon("M4 4 H12 L20.5 12.5 L12.5 20.5 L4 12 Z M8 8 V8.1")
    val clock = icon("M4 12 A8 8 0 1 0 20 12 A8 8 0 1 0 4 12 M12 7.5 V12 L15 14")
    val swap = icon("M4 8.5 H19 L15.5 5 M20 15.5 H5 L8.5 19")
    val leave = icon("M13 4.5 H5 V19.5 H13 M10 12 H20 M16.5 8.5 L20 12 L16.5 15.5")
    val back = icon("M14.5 5.5 L8 12 L14.5 18.5")
    val down = icon("M6 9 L12 15 L18 9")
    val check = icon("M5 12.5 L10 17.5 L19.5 7")
    val compass = icon("M3.5 12 A8.5 8.5 0 1 0 20.5 12 A8.5 8.5 0 1 0 3.5 12 M15.5 8.5 L13.5 13.5 L8.5 15.5 L10.5 10.5 Z")
    val more = icon("M5.4 12 A.6 .6 0 1 0 6.6 12 A.6 .6 0 1 0 5.4 12 M11.4 12 A.6 .6 0 1 0 12.6 12 A.6 .6 0 1 0 11.4 12 M17.4 12 A.6 .6 0 1 0 18.6 12 A.6 .6 0 1 0 17.4 12")
    val playlist = icon("M4 6 H16 M4 11 H16 M4 16 H10 M17 13.5 V20.5 M13.5 17 H20.5")
    val lock = icon("M6 11 H18 V20 H6 Z M8.5 11 V8 A3.5 3.5 0 0 1 15.5 8 V11")
    val star = icon("M12 3.8 L14.5 9.2 L20.4 9.9 L16 14 L17.2 19.8 L12 16.9 L6.8 19.8 L8 14 L3.6 9.9 L9.5 9.2 Z")
    private const val THUMB = "M3 10 H7 V21 H3 Z M7 10 L12 2 C15 2 15 5 14 9 H19 Q22 9 21 13 L19 19 Q18.5 21 16 21 H7"
    /** By [SIGNALS]' ids, as on the web. */
    val signals = mapOf("up" to icon(THUMB), "down" to icon(THUMB, turned = 180f), "not_interested" to icon("M3 12 A9 9 0 1 0 21 12 A9 9 0 1 0 3 12 M6 6 L18 18"))
}

/** A phone page's margin at each side. Its rows scroll past it, to the screen's edges.
 *  None on a TV: the remote would leave a tile against the edge, which some screens cut off. */
internal val LocalMargin = compositionLocalOf { 0.dp }

/** Up to as wide as the screen, inside a page with margins. */
@Composable
internal fun Modifier.toEdges(): Modifier {
    val side = LocalMargin.current
    return layout { child, within ->
        val both = 2 * side.roundToPx()
        val placed = child.measure(within.copy(minWidth = 0, maxWidth = within.maxWidth + both))
        layout(within.constrainWidth(placed.width - both), placed.height) { placed.place(-side.roundToPx(), 0) }
    }
}

/** A page's row of tiles. [above]: room above and below them. */
@Composable
internal fun TileRow(gap: Dp = 12.dp, state: LazyListState = rememberLazyListState(), above: Dp = 0.dp, tiles: LazyListScope.() -> Unit) =
    LazyRow(Modifier.toEdges(), state, PaddingValues(horizontal = LocalMargin.current, vertical = above), horizontalArrangement = Arrangement.spacedBy(gap), content = tiles)

/** A page's row of chips and buttons. */
@Composable
internal fun ChipRow(chips: @Composable RowScope.() -> Unit) =
    Row(Modifier.toEdges().horizontalScroll(rememberScrollState()).padding(horizontal = LocalMargin.current), Arrangement.spacedBy(8.dp), Alignment.CenterVertically, chips)

/** One of the choices side by side, in amber when chosen, as on the web (D168). [menu]: it opens a list. */
@Composable
internal fun Chip(on: Boolean, act: () -> Unit, label: String, modifier: Modifier = Modifier, enabled: Boolean = true, menu: Boolean = false) = MaterialTheme.colorScheme.run {
    FilterChip(on, act, { Text(label) }, modifier, enabled, trailingIcon = if (menu) ({ Icon(Icons.down, null, Modifier.size(16.dp)) }) else null, shape = CircleShape,
        colors = FilterChipDefaults.filterChipColors(labelColor = onSurfaceVariant, selectedContainerColor = primary, selectedLabelColor = onPrimary, selectedTrailingIconColor = onPrimary),
        border = FilterChipDefaults.filterChipBorder(enabled, on, borderColor = outlineVariant))
}

/** A chip that opens a list. [on]: something in it was chosen, which narrows the page. */
@Composable
internal fun MenuChip(label: String, on: Boolean, spoken: String, modifier: Modifier = Modifier, open: () -> Unit) =
    Chip(on, open, label, modifier.semantics { contentDescription = spoken; role = Role.Button }, menu = true)

/** Any button beside a page's main one, as on the web (D168). [danger]: it deletes something. */
@Composable
internal fun SideButton(act: () -> Unit, modifier: Modifier = Modifier, enabled: Boolean = true, danger: Boolean = false, content: @Composable RowScope.() -> Unit) = MaterialTheme.colorScheme.run {
    OutlinedButton(act, modifier, enabled, colors = ButtonDefaults.outlinedButtonColors(containerColor = if (danger) Color.Transparent else SIDE, contentColor = if (danger) error else onSurface),
        border = BorderStroke(1.dp, if (danger) error else outlineVariant), content = content)
}
private val SIDE = Color(0xff131722)

/** The phone apps' main places. A TV has no tab bar: its remote walks Home's own buttons. */
internal enum class Tab(val label: String, val icon: ImageVector) {
    HOME("Home", Icons.home), SEARCH("Search", Icons.search), LIVE("Live TV", Icons.tv), DOWNLOADS("Downloads", Icons.download), SETTINGS("Settings", Icons.settings)
}

/** Live TV only for a profile that has it, as in the web's sidebar. */
internal fun tabs(libraries: List<Library>) = Tab.entries.filter { it != Tab.LIVE || libraries.any { library -> library.kind == "livetv" } }

@Composable
internal fun TabBar(tabs: List<Tab>, chosen: Tab, enabled: Boolean, choose: (Tab) -> Unit) = Row(Modifier.fillMaxWidth().padding(top = 6.dp)) {
    tabs.forEach { tab ->
        val tint = if (tab == chosen) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurfaceVariant
        Column(Modifier.weight(1f).clip(RoundedCornerShape(14.dp)).selectable(tab == chosen, enabled, Role.Tab) { choose(tab) }.padding(vertical = 6.dp),
            horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(3.dp)) {
            Icon(tab.icon, null, tint = tint)
            Text(tab.label, color = tint, style = MaterialTheme.typography.labelSmall, maxLines = 1)
        }
    }
}

/** A row's heading. [all]: the page the row is a part of. */
@Composable
internal fun RowTitle(title: String, all: (() -> Unit)? = null, modifier: Modifier = Modifier) =
    Row((if (all == null) modifier else modifier.clip(RoundedCornerShape(6.dp)).clickable(role = Role.Button, onClick = all)).semantics(mergeDescendants = true) { heading() }) {
        Text(title, style = MaterialTheme.typography.titleLarge)
        if (all != null) Text("  ›", Modifier.clearAndSetSemantics {}, color = MaterialTheme.colorScheme.onSurfaceVariant, style = MaterialTheme.typography.titleLarge)
    }

/** Home's first line on a phone: whose Home it is, too. [tvs]: opens the TVs it can play on (D190). */
@Composable
internal fun HomeHead(viewer: Viewer?, enabled: Boolean, remote: Remote?, tvs: () -> Unit, settings: () -> Unit) =
    Row(Modifier.fillMaxWidth().padding(vertical = 6.dp), Arrangement.spacedBy(4.dp), Alignment.CenterVertically) {
        Text("Parlour", Modifier.weight(1f), color = MaterialTheme.colorScheme.primary, style = MaterialTheme.typography.headlineMedium)
        if (remote != null) TvButton(remote, enabled, tvs)
        if (viewer != null) Avatar(viewer, Modifier.clip(CircleShape).clickable(enabled = enabled, role = Role.Button, onClick = settings)
            .clearAndSetSemantics { contentDescription = "Settings for ${viewer.name}"; role = Role.Button; onClick { settings(); true } })
    }

/** Pulled down from its top, the page loads [again]; null when it can't. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun Pulled(again: (() -> Unit)?, busy: Boolean, modifier: Modifier = Modifier, content: @Composable BoxScope.() -> Unit) {
    val state = rememberPullToRefreshState()
    var pulled by remember { mutableStateOf(false) }
    LaunchedEffect(busy) { if (!busy) pulled = false }
    Box(modifier.pullToRefresh(pulled && busy, state, enabled = again != null) { pulled = true; again?.invoke() }) {
        content()
        PullToRefreshDefaults.Indicator(state, pulled && busy, Modifier.align(Alignment.TopCenter))
    }
}

/** Dragging a page closes the keyboard, which takes the tab bar's place. */
@Composable
internal fun Dragged(list: LazyListState) {
    val focus = LocalFocusManager.current
    LaunchedEffect(list) { list.interactionSource.interactions.collect { if (it is DragInteraction.Start) focus.clearFocus() } }
}

/** How long the app was away before what it shows is asked for again. */
private const val AWAY = 5 * 60_000L

/** Calls [again] when the app comes back into view after a while. */
@Composable
internal fun Returning(again: () -> Unit) {
    val latest by rememberUpdatedState(again)
    var left by remember { mutableStateOf<Long?>(null) }
    LifecycleStartEffect(Unit) {
        left?.let { if (wallClock() - it > AWAY) latest() }
        onStopOrDispose { left = wallClock() }
    }
}

/** Does [work] now, and again every [pause] ms while the app is in view. */
@Composable
internal fun Every(pause: Long, vararg keys: Any?, work: suspend () -> Unit) {
    val life = LocalLifecycleOwner.current.lifecycle
    LaunchedEffect(*keys) {
        while (true) {
            work()
            delay(pause)
            life.currentStateFlow.first { it.isAtLeast(Lifecycle.State.STARTED) }
        }
    }
}

/** The ones the apps have pages for. */
internal val Browse?.opened get() = this?.libraries.orEmpty().filter { it.kind in listOf("movies", "shows", "audiobooks", "podcasts", "music", "livetv", "radio") }

/** What a library holds, in a few words; null when the server doesn't say. */
internal val Library.holds get() = itemCount?.let { count ->
    val (one, many) = when (kind) {
        "movies" -> "film" to "films"
        "shows", "podcasts" -> "show" to "shows"
        "music" -> "album" to "albums"
        "livetv" -> "channel" to "channels"
        "radio" -> "station" to "stations"
        else -> "book" to "books"
    }
    "$count ${if (count == 1L) one else many}"
}

/** A library's picture: its kind's colour and icon. */
private fun look(kind: String) = when (kind) {
    "movies" -> Icons.film to Color(0xff6b4a34)
    "shows" -> Icons.tv to Color(0xff35506b)
    "audiobooks" -> Icons.book to Color(0xff5c4a6e)
    "podcasts" -> Icons.microphone to Color(0xff6e3f55)
    "music" -> Icons.note to Color(0xff2f5f57)
    "livetv" -> Icons.signal to Color(0xff4b5a35)
    else -> Icons.radio to Color(0xff6a5a2e)
}

/** Home's libraries, as on the web: over a title's backdrop when there is one. */
@Composable
internal fun LibraryTiles(libraries: List<Library>, enabled: Boolean, open: (Library) -> Unit, modifier: @Composable (Library) -> Modifier = { Modifier }, picture: @Composable (String, Modifier) -> Unit) =
    Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
        RowTitle(RAIL_LABELS.getValue("libraries"))
        TileRow { items(libraries, key = { it.id }) { library ->
            val (icon, color) = look(library.kind)
            Box(modifier(library).width(168.dp).aspectRatio(16f / 9).clip(RoundedCornerShape(12.dp)).background(Brush.linearGradient(listOf(color, Color(0xff171c2a))))
                .clickable(enabled = enabled, role = Role.Button) { open(library) }) {
                library.artItemId?.let {
                    picture("items/$it/artwork/backdrop?v=w780", Modifier.fillMaxSize())
                    Box(Modifier.fillMaxSize().background(Brush.verticalGradient(0f to Color(0x59000000), .4f to Color(0x1a000000), 1f to Color(0xcc000000))))
                }
                Icon(icon, null, Modifier.padding(12.dp), tint = Color.White)
                Column(Modifier.align(Alignment.BottomStart).padding(horizontal = 12.dp, vertical = 9.dp)) {
                    Text(library.name, color = Color.White, style = MaterialTheme.typography.titleSmall, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    library.holds?.let { Text(it, color = Color(0xffd6dbe6), style = MaterialTheme.typography.bodySmall, maxLines = 1) }
                }
            }
        } }
    }

/** What the web's sidebar lists first and a tab bar has no room for. */
@Composable
internal fun Places(enabled: Boolean, discover: () -> Unit, requests: () -> Unit) = ChipRow {
    listOf(Triple("Discover", Icons.compass, discover), Triple("Requests", Icons.inbox, requests)).forEach { (label, icon, open) ->
        AssistChip(open, { Text(label) }, enabled = enabled, leadingIcon = { Icon(icon, null, Modifier.size(18.dp)) }, shape = CircleShape, border = null,
            colors = AssistChipDefaults.assistChipColors(containerColor = MaterialTheme.colorScheme.surface, labelColor = MaterialTheme.colorScheme.onSurface, leadingIconContentColor = MaterialTheme.colorScheme.primary))
    }
}

/** A poster's width in a row on a phone. */
internal val POSTER = 126.dp

/** In the place of a picture a title doesn't have, as on the web: its first letter. [named]: its name too, on a poster. */
@Composable
internal fun StandIn(title: String, letters: String = title.take(1).uppercase(), named: Boolean = false) = Column(Modifier.fillMaxSize().background(Brush.linearGradient(listOf(Color(0xff2a3350), Color(0xff171c2a)))).clearAndSetSemantics {},
    Arrangement.Center, Alignment.CenterHorizontally) {
    Text(letters, color = MaterialTheme.colorScheme.primary, fontSize = 32.sp, lineHeight = 38.sp, fontWeight = FontWeight.Bold)
    if (named) Text(title, Modifier.padding(horizontal = 10.dp), color = MaterialTheme.colorScheme.onSurfaceVariant, style = MaterialTheme.typography.bodySmall, textAlign = TextAlign.Center, maxLines = 3, overflow = TextOverflow.Ellipsis)
}

/** How much of it was watched, up to 1; null for none of it, or when its length isn't known. */
internal val Video.watched get() = durationMs?.takeIf { it > 0 }?.let { ((positionMs ?: userState?.positionMs ?: 0).toFloat() / it).coerceAtMost(1f) }?.takeIf { it > 0 }

/** One of Continue watching, or an extra: a wide picture with its place along the bottom. */
@Composable
internal fun WideFace(video: Video, picture: @Composable (Modifier) -> Unit) {
    Box(Modifier.fillMaxWidth().aspectRatio(16f / 9).clip(RoundedCornerShape(12.dp)).background(MaterialTheme.colorScheme.surface)) {
        if (video.wideArtwork == null && video.posterId == null) StandIn(video.seriesTitle ?: video.title, named = true) else picture(Modifier.fillMaxSize())
        video.watched?.let { PlaceBar(it, "${(it * 100).toInt()}% watched") }
        WatchedMark(video)
        if (video.available == false) Unavailable()
    }
    Spacer(Modifier.height(8.dp))
    Text(video.seriesTitle ?: video.title, style = MaterialTheme.typography.titleSmall, maxLines = 1, overflow = TextOverflow.Ellipsis)
    Text(video.tileLine,
        style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1, overflow = TextOverflow.Ellipsis)
}

@Composable
internal fun Avatar(viewer: Viewer, modifier: Modifier = Modifier, letter: TextStyle = MaterialTheme.typography.titleMedium) = Box(modifier.size(36.dp).clip(CircleShape)
    .background(viewer.avatarColor?.drop(1)?.toLongOrNull(16)?.let { Color(0xff000000 or it) } ?: MaterialTheme.colorScheme.surfaceVariant), Alignment.Center) {
    Text(viewer.name.take(1).uppercase(), Modifier.clearAndSetSemantics {}, color = Color.White, style = letter)
}

/** Who is watching, as on the web: everyone's circle over their name (D168). [focus]: where a remote can go; true for where it starts. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun Profiles(profiles: List<Viewer>, enabled: Boolean, focus: @Composable (Boolean) -> Modifier = { Modifier }, choose: (Viewer) -> Unit) =
    Column(horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(20.dp)) {
        Text("Who’s watching?", Modifier.fillMaxWidth(), style = MaterialTheme.typography.headlineLarge, textAlign = TextAlign.Center)
        FlowRow(Modifier.fillMaxWidth(), Arrangement.spacedBy(8.dp, Alignment.CenterHorizontally), Arrangement.spacedBy(8.dp)) { profiles.forEach { viewer ->
            Column(focus(viewer == profiles.first()).width(116.dp).clip(RoundedCornerShape(16.dp)).clickable(enabled = enabled, role = Role.Button) { choose(viewer) }.padding(10.dp),
                Arrangement.spacedBy(10.dp), Alignment.CenterHorizontally) {
                Avatar(viewer, Modifier.size(84.dp), MaterialTheme.typography.headlineLarge)
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                    Text(viewer.name, Modifier.weight(1f, fill = false), maxLines = 2, overflow = TextOverflow.Ellipsis, textAlign = TextAlign.Center)
                    if (viewer.hasPin) Icon(Icons.lock, null, Modifier.size(16.dp).says("Has a PIN"), tint = MaterialTheme.colorScheme.onSurfaceVariant)
                }
            }
        } }
    }

/** One part of the profile's preferences, with a page of its own on phones. */
internal enum class Preference(val label: String, val icon: ImageVector) {
    PLAYBACK("Playback", Icons.play), SUBTITLES("Subtitles", Icons.captions), PROFILE("Profile", Icons.person), HOME("Home Screen", Icons.home)
}

internal class SettingsRow(val label: String, val icon: ImageVector, val open: () -> Unit)

/** The web's pages for admins (D120), in its sidebar's order. */
private val ADMIN = listOf(
    Triple("Dashboard", Icons.dashboard, "admin"), Triple("General", Icons.settings, "admin/general"), Triple("Users", Icons.people, "admin/users"),
    Triple("Library", Icons.folder, "admin/library"), Triple("Podcasts", Icons.microphone, "admin/podcasts"), Triple("Live TV", Icons.tv, "admin/livetv"),
    Triple("Streaming", Icons.signal, "admin/streaming"), Triple("Integrations", Icons.link, "admin/integrations"), Triple("Metadata", Icons.tag, "admin/metadata"),
    Triple("Sessions", Icons.play, "admin/sessions"), Triple("Jobs", Icons.clock, "admin/jobs"), Triple("Activity", Icons.chart, "admin/activity"),
    Triple("Import / Export", Icons.swap, "admin/import-export"))

/** [admin] opens one of the web's admin pages; null for everyone else. */
internal fun LazyListScope.settings(viewer: Viewer, server: String, enabled: Boolean, preference: (Preference) -> Unit, yours: List<SettingsRow>, admin: ((String) -> Unit)?, account: List<SettingsRow>) {
    item(key = "who") { Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(14.dp)) {
        Avatar(viewer, Modifier.size(52.dp))
        Column { Text(viewer.name, style = MaterialTheme.typography.titleLarge); Quiet(server.removePrefix("https://")) }
    } }
    group("${viewer.name}’s preferences", Preference.entries.map { SettingsRow(it.label, it.icon) { preference(it) } }, enabled)
    group("Activity and requests", yours, enabled)
    if (admin != null) group("Server", ADMIN.map { (label, icon, page) -> SettingsRow(label, icon) { admin(page) } }, enabled)
    group("This device", account, enabled)
}

private fun LazyListScope.group(title: String, rows: List<SettingsRow>, enabled: Boolean) {
    if (rows.isNotEmpty()) item(key = title) { Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Text(title, Modifier.padding(start = 4.dp, top = 8.dp), style = MaterialTheme.typography.titleSmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
        Column(Modifier.fillMaxWidth().clip(RoundedCornerShape(14.dp)).background(Color(0xff171c2a))) { rows.forEachIndexed { i, row ->
            if (i > 0) HorizontalDivider(Modifier.padding(start = 54.dp), color = Color(0xff262d40))
            Row(Modifier.fillMaxWidth().clickable(enabled = enabled, role = Role.Button, onClick = row.open).padding(horizontal = 16.dp, vertical = 14.dp),
                verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(16.dp)) {
                Icon(row.icon, null, Modifier.size(22.dp), tint = MaterialTheme.colorScheme.primary)
                Text(row.label, Modifier.weight(1f))
                Text("›", Modifier.clearAndSetSemantics {}, color = MaterialTheme.colorScheme.onSurfaceVariant, style = MaterialTheme.typography.titleLarge)
            }
        } }
    } }
}

/** A title that a search outside the library found. [note]: whether it is here, or on its way. */
@Composable
internal fun FoundRow(name: String, note: String?, modifier: Modifier, enabled: Boolean, open: () -> Unit) =
    Row(modifier.fillMaxWidth().clip(RoundedCornerShape(12.dp)).background(MaterialTheme.colorScheme.surface).clickable(enabled = enabled, role = Role.Button, onClick = open).padding(14.dp),
        Arrangement.spacedBy(12.dp), Alignment.CenterVertically) {
        Text(name, Modifier.weight(1f))
        note?.let { Quiet(it) }
    }

private fun episodesLeft(count: Long) = if (count == 1L) "1 episode left" else "$count episodes left"

/** On a picture's corner: a tick once it was watched, or how many episodes are left (D163). */
@Composable
internal fun BoxScope.WatchedMark(video: Video) {
    val left = video.unwatchedEpisodes ?: 0
    val watched = video.userState?.played == true
    if (!watched && left == 0L) return
    Box(Modifier.align(Alignment.TopEnd).padding(6.dp).height(22.dp).widthIn(min = 22.dp).clip(CircleShape).background(MaterialTheme.colorScheme.primary)
        .says(if (watched) "Watched" else episodesLeft(left)).padding(horizontal = 6.dp), Alignment.Center) {
        Text(if (watched) "✓" else "$left", color = MaterialTheme.colorScheme.onPrimary, style = MaterialTheme.typography.labelMedium, fontWeight = FontWeight.Bold)
    }
}

/** A film's or an episode's wide picture beside its name, with how much of it was watched. The words say that too. */
@Composable
internal fun Still(video: Video, picture: @Composable (Modifier) -> Unit) =
    Box(Modifier.width(128.dp).aspectRatio(16f / 9).clip(RoundedCornerShape(8.dp)).background(Brush.verticalGradient(listOf(Color(0xff2a3350), Color(0xff171c2a)))).clearAndSetSemantics {}) {
        picture(Modifier.fillMaxSize())
        WatchedMark(video)
        video.watched?.let { PlaceBar(it) }
    }

/** A season of a show, or an episode of a season. [pictured]: some episode beside it has a still. */
@Composable
internal fun ChildRow(video: Video, pictured: Boolean, modifier: Modifier, enabled: Boolean, open: () -> Unit, picture: @Composable (Modifier) -> Unit) =
    Row(modifier.fillMaxWidth().clip(RoundedCornerShape(12.dp)).background(MaterialTheme.colorScheme.surface).clickable(enabled = enabled, role = Role.Button, onClick = open).padding(10.dp),
        verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
        val watched = video.userState?.played == true
        if (pictured) Still(video, picture)
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(3.dp)) {
            Text(video.listed, style = MaterialTheme.typography.titleSmall, maxLines = 2, overflow = TextOverflow.Ellipsis)
            val left = video.unwatchedEpisodes
            val line = listOfNotNull(runtime(video.durationMs), "Unavailable".takeIf { video.available == false },
                if (watched) "Watched" else if (left != null && left > 0) episodesLeft(left) else null).joinToString(" · ")
            if (line.isNotEmpty()) Text(line, style = MaterialTheme.typography.bodySmall,
                color = if (video.available == false) MaterialTheme.colorScheme.error else MaterialTheme.colorScheme.onSurfaceVariant)
        }
        if (video.kind == "season") Text("›", Modifier.clearAndSetSemantics {}, color = MaterialTheme.colorScheme.onSurfaceVariant, style = MaterialTheme.typography.titleLarge)
    }

/** Home's On now row, kept current while [shown] (D164). [changes]: asked for at once when it does. */
@Composable
internal fun rememberOnNow(api: Phone?, profile: String?, changes: Int?, home: Browse?, shown: Boolean): List<Channel> {
    var channels by remember(api, profile) { mutableStateOf(emptyList<Channel>()) }
    if (shown && api != null && home?.libraries.orEmpty().any { it.kind == "livetv" }) Every(60_000, api, profile, changes) {
        try { channels = api.onNow() }
        catch (e: CancellationException) { throw e }
        catch (_: Exception) { /* The rest of Home still shows. */ }
    }
    return channels
}

/** What is on a channel, its logo in the middle. */
@Composable
internal fun OnNowTile(channel: Channel, logo: @Composable (Modifier) -> Unit) {
    val on = channel.now ?: return
    Box(Modifier.fillMaxWidth().aspectRatio(16f / 9).clip(RoundedCornerShape(12.dp)).background(Brush.verticalGradient(listOf(Color(0xff2a3350), Color(0xff171c2a)))), Alignment.Center) {
        logo(Modifier.fillMaxWidth(.5f).fillMaxHeight(.6f))
        PlaceBar(on.progress(wallClock()))
    }
    Spacer(Modifier.height(8.dp))
    Text(on.title, style = MaterialTheme.typography.titleSmall, maxLines = 1, overflow = TextOverflow.Ellipsis)
    Text(channel.label, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1, overflow = TextOverflow.Ellipsis)
}

private val LETTERS = listOf<Char?>(null) + ('A'..'Z')

/** Down a library's side, in the page's margin: tap or slide to a letter; # starts at the top. */
@Composable
internal fun LetterIndex(titles: LibraryTitles, modifier: Modifier) {
    var under by remember { mutableStateOf<Int?>(null) }
    var height by remember { mutableIntStateOf(1) }
    fun go(index: Int) = titles.show(titles.filter.copy(from = LETTERS[index]))
    fun at(y: Float) = (y / height * LETTERS.size).toInt().coerceIn(LETTERS.indices)
    // Its background ends the rows of chips, which would run under the letters.
    Column(modifier.fillMaxHeight().background(MaterialTheme.colorScheme.background).padding(end = LocalMargin.current - 18.dp).width(18.dp).padding(vertical = 8.dp).onSizeChanged { height = it.height.coerceAtLeast(1) }.pointerInput(titles) {
        detectVerticalDragGestures({ under = at(it.y) }, { under?.let(::go); under = null }, { under = null }) { change, _ -> under = at(change.position.y) }
    }, horizontalAlignment = Alignment.CenterHorizontally) {
        LETTERS.forEachIndexed { i, letter ->
            val chosen = under?.let { it == i } ?: (titles.filter.from == letter)
            Box(Modifier.weight(1f).fillMaxWidth().clickable { go(i) }.semantics { contentDescription = letter?.let { "Go to $it" } ?: "Go to the start" }, Alignment.Center) {
                Text("${letter ?: '#'}", Modifier.clearAndSetSemantics {}, fontSize = 10.sp, lineHeight = 11.sp, fontWeight = if (chosen) FontWeight.Bold else null,
                    color = if (chosen) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurfaceVariant)
            }
        }
    }
}
