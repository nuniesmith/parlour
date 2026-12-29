import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.semantics.text
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlin.math.roundToInt
import parlour.api.*

/** Between a page's parts, and between the rows of a list. */
internal val PAGE_GAP = 14.dp

/** A thin line under one of a list's rows, halfway to the next. */
@Composable
internal fun Modifier.ruled(): Modifier {
    val line = MaterialTheme.colorScheme.outlineVariant
    return drawBehind { drawRect(line, Offset(0f, size.height + PAGE_GAP.toPx() / 2), Size(size.width, 1.dp.toPx())) }
}

/** A row on a card of its own. [on]: it is playing. */
@Composable
internal fun Modifier.card(on: Boolean = false): Modifier = RoundedCornerShape(12.dp).let { shape ->
    clip(shape).background(MaterialTheme.colorScheme.surface).then(if (on) Modifier.border(1.dp, MaterialTheme.colorScheme.primary, shape) else Modifier)
}

/** Whether a setting is on; its row is what is tapped. One that can't be changed still says which. */
@Composable
internal fun OnOff(on: Boolean, enabled: Boolean = true) = MaterialTheme.colorScheme.run {
    Switch(on, null, enabled = enabled, colors = SwitchDefaults.colors(disabledCheckedTrackColor = primary.copy(alpha = .5f), disabledCheckedThumbColor = onPrimary))
}

/** The star beside a station or a channel. */
@Composable
internal fun Star(of: String, on: Boolean, modifier: Modifier = Modifier, enabled: Boolean = true, star: () -> Unit) =
    TextButton(star, modifier.semantics { contentDescription = "Favourite $of"; stateDescription = if (on) "On" else "Off" }, enabled) {
        Text(if (on) "★" else "☆", color = if (on) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurfaceVariant, style = MaterialTheme.typography.titleLarge)
    }

/** A row's ⋯ button and what it offers, as on the web (D168). [onPicture]: over a cover's corner.
 *  [instead]: offers it in another way, given what closes that. */
@Composable
internal fun More(of: String, acts: List<Pair<String, () -> Unit>>, modifier: Modifier = Modifier, enabled: Boolean = true, onPicture: Boolean = false,
                  instead: (@Composable (() -> Unit) -> Unit)? = null) = Box {
    var open by remember { mutableStateOf(false) }
    val place = if (onPicture) Modifier.padding(5.dp).size(30.dp).background(Color(0xa6000000), CircleShape) else Modifier.size(40.dp)
    Box(modifier.then(place).clip(CircleShape).clickable(enabled, role = Role.Button) { open = true }.semantics { contentDescription = "More for $of" }, Alignment.Center) {
        Icon(Icons.more, null, tint = if (onPicture) Color.White else MaterialTheme.colorScheme.onSurfaceVariant)
    }
    if (instead == null) DropdownMenu(open, { open = false }) { acts.forEach { (name, act) -> DropdownMenuItem({ Text(name) }, { open = false; act() }) } }
    else if (open) instead { open = false }
}

/** The heart beside a song. */
@Composable
internal fun Heart(of: String, liked: Boolean, modifier: Modifier = Modifier, enabled: Boolean = true, like: (Boolean) -> Unit) =
    Box(modifier.size(40.dp).clip(CircleShape).toggleable(liked, enabled, Role.Checkbox, like).semantics { contentDescription = "Like $of" }, Alignment.Center) {
        Text(if (liked) "♥" else "♡", Modifier.clearAndSetSemantics {}, color = if (liked) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurfaceVariant, fontSize = 20.sp)
    }

/** A row's own Play, or Resume. */
@Composable
internal fun SmallPlay(of: String, begun: Boolean, modifier: Modifier = Modifier, enabled: Boolean = true, play: () -> Unit) = (if (begun) "Resume" else "Play").let { word ->
    Button(play, modifier.height(34.dp).semantics { contentDescription = "$word $of" }, enabled, contentPadding = PaddingValues(horizontal = 14.dp)) { Text(word, Modifier.clearAndSetSemantics {}) }
}

/** What a mark says to a screen reader. As text, because an iPhone reads a description in place of the words beside it. */
internal fun Modifier.says(words: String) = clearAndSetSemantics { text = AnnotatedString(words) }

/** What the profile heard of an episode: a dot while it is new, then a ring, then a tick. */
@Composable
internal fun EpisodeMark(episode: Episode) {
    val (amber, line) = MaterialTheme.colorScheme.run { primary to outlineVariant }
    val finished = episode.progress.finished
    val part = episode.lengthMs?.takeIf { it > 0 }?.let { (episode.progress.positionMs.toFloat() / it).coerceIn(0f, 1f) } ?: 0f
    val begun = episode.progress.positionMs > 0
    Box(Modifier.size(20.dp).says(if (finished) "Played" else if (begun) "${(part * 100).roundToInt()}% played" else "New").drawBehind {
        val ring = Stroke(3.dp.toPx(), cap = StrokeCap.Round)
        val inset = 2.dp.toPx()
        if (finished) drawCircle(amber)
        else if (!begun) drawCircle(amber, 4.dp.toPx())
        else {
            drawCircle(line, size.minDimension / 2 - inset, style = ring)
            drawArc(amber, -90f, 360 * part, false, Offset(inset, inset), Size(size.width - 2 * inset, size.height - 2 * inset), style = ring)
        }
    }, Alignment.Center) { if (finished) Icon(Icons.check, null, Modifier.size(14.dp), tint = MaterialTheme.colorScheme.onPrimary) }
}

/** Along a picture's bottom: how much of it is behind the viewer, from 0 to 1. */
@Composable
internal fun BoxScope.PlaceBar(part: Float, spoken: String? = null) = Box(Modifier.align(Alignment.BottomStart).fillMaxWidth().height(4.dp).background(Color(0x99000000))
    .then(if (spoken == null) Modifier else Modifier.says(spoken))) {
    Box(Modifier.fillMaxWidth(part).fillMaxHeight().background(MaterialTheme.colorScheme.primary))
}

/** A word on a cover's corner. */
@Composable
private fun Tag(word: String, modifier: Modifier, back: Color = MaterialTheme.colorScheme.primary, ink: Color = MaterialTheme.colorScheme.onPrimary) =
    Text(word, modifier.padding(6.dp).clip(RoundedCornerShape(5.dp)).background(back).padding(horizontal = 6.dp, vertical = 2.dp),
        color = ink, style = MaterialTheme.typography.labelSmall, fontWeight = FontWeight.SemiBold)

/** On the picture of something whose file is gone. */
@Composable
internal fun BoxScope.Unavailable() = Tag("Unavailable", Modifier.align(Alignment.BottomStart).padding(bottom = 4.dp), Color(0xb3000000), MaterialTheme.colorScheme.error)

/** A name, a show's author for one, in small capitals. Screen readers get it as it is written. */
@Composable
internal fun Capitals(name: String) = Text(name.uppercase(), Modifier.says(name), color = MaterialTheme.colorScheme.onSurfaceVariant,
    style = MaterialTheme.typography.labelSmall, letterSpacing = .6.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)

/** A film's or a show's [poster]. [without]: the name to put in its place, when there is none. */
@Composable
internal fun PosterFrame(poster: ImageBitmap?, without: String?, modifier: Modifier) =
    Box(modifier.aspectRatio(2f / 3).clip(RoundedCornerShape(12.dp)).background(MaterialTheme.colorScheme.surface)) {
        if (poster != null) Image(poster, null, Modifier.fillMaxSize(), contentScale = ContentScale.Crop)
        else if (without != null) StandIn(without, named = true)
    }

/** What a tile says under its picture. */
@Composable
internal fun Named(name: String, vararg lines: String?) {
    Text(name, Modifier.padding(top = 8.dp), style = MaterialTheme.typography.titleSmall, maxLines = 2, overflow = TextOverflow.Ellipsis)
    lines.forEach { if (!it.isNullOrEmpty()) Text(it, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1, overflow = TextOverflow.Ellipsis) }
}

/** A book's tile: its [cover] with how far the profile is, its title and [lines] (D168). [place]: in the series it is listed under.
 *  [tag]: on the corner. [more]: what can be done with it there. */
@Composable
internal fun BookFace(book: Book, lines: List<String>, place: String? = null, tag: String? = if (book.progress?.finished == true) "Finished" else null,
                      more: @Composable () -> Unit = {}, cover: @Composable () -> Unit) {
    Box(Modifier.clip(RoundedCornerShape(10.dp))) {
        cover()
        if (tag != null) Tag(tag, Modifier.align(Alignment.TopStart))
        if (book.available == false) Unavailable()
        val at = book.resumePosition
        if (at > 0 && book.durationMs > 0) PlaceBar((at.toFloat() / book.durationMs).coerceIn(0f, 1f))
        Box(Modifier.align(Alignment.TopEnd)) { more() }
    }
    if (place != null) Text(place, Modifier.padding(top = 8.dp), color = MaterialTheme.colorScheme.primary, style = MaterialTheme.typography.bodySmall)
    Named(book.title, *lines.toTypedArray())
}

/** A series' [cover], with how many books it has; a tick once the profile finished them all. */
@Composable
internal fun SeriesFace(series: Series, cover: @Composable () -> Unit) {
    Box(Modifier.clip(RoundedCornerShape(10.dp))) {
        cover()
        if (series.bookCount > 0 && series.finishedCount == series.bookCount) Tag("✓", Modifier.align(Alignment.TopStart).clearAndSetSemantics {})
        Tag("${series.bookCount}", Modifier.align(Alignment.TopEnd).clearAndSetSemantics {}, Color(0xb3000000), Color.White)
    }
    Named(series.name, series.counts)
}

/** A podcast's tile. Search doesn't count its episodes. */
@Composable
internal fun ShowFace(show: Show, cover: @Composable () -> Unit) {
    cover()
    Named(show.title)
    show.author?.let { Capitals(it) }
    if (show.episodeCount != null) Quiet(show.counts)
}
