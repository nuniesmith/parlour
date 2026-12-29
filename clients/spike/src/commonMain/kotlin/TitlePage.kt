import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import parlour.api.Video

/** An item's poster or cover, as a path under /api/v1/. */
internal fun posterPath(id: String, large: Boolean = false) = "items/$id/artwork/poster?v=${if (large) "w780" else "w300"}"

/** A film's or show's backdrop, or an episode's still, as a path under /api/v1/. */
internal val Video.widePicture get() = images.orEmpty().filter { it.path.isNotEmpty() && !it.path.startsWith("pending:") }
    .let { all -> all.find { it.kind == "backdrop" } ?: all.find { it.kind == "still" } }?.let { "items/$id/artwork/${it.kind}?v=w1280" }

private fun pictureHeight(width: Dp, height: Dp) = minOf(width * .72f, height * .42f)

/** How far down its list a title's words start, so that its picture shows above them.
 *  [top]: how far down the screen the list starts. */
internal fun underPicture(width: Dp, height: Dp, top: Dp) = if (width > height) 0.dp else (pictureHeight(width, height) * .62f - top).coerceAtLeast(0.dp)

/** A title's wide picture, behind its page: across the top of the screen, or at the right of one
 *  that is wider than tall. It fades as [scroll] takes the title away. */
@Composable
internal fun Backdrop(scroll: LazyListState, picture: @Composable (Modifier) -> Unit) = BoxWithConstraints(Modifier.fillMaxSize()) {
    val beside = maxWidth > maxHeight
    val width = if (beside) maxWidth * .7f else maxWidth
    val height = if (beside) minOf(width * 9 / 16, maxHeight * .85f) else pictureHeight(maxWidth, maxHeight)
    val page = MaterialTheme.colorScheme.background
    Box(Modifier.align(Alignment.TopEnd).size(width, height).graphicsLayer {
        val first = scroll.layoutInfo.visibleItemsInfo.firstOrNull()?.takeIf { it.index == 0 }
        val gone = scroll.firstVisibleItemScrollOffset.toFloat()
        translationY = -gone
        alpha = if (first == null || first.size == 0) 0f else 1 - (gone / first.size).coerceIn(0f, 1f)
    }) {
        picture(Modifier.fillMaxSize())
        // Dark behind the clock and Back, and into the page where the words start.
        Box(Modifier.fillMaxSize().background(Brush.verticalGradient(0f to page.copy(alpha = .6f), .35f to page.copy(alpha = 0f), .5f to page.copy(alpha = 0f), 1f to page)))
        if (beside) Box(Modifier.fillMaxSize().background(Brush.horizontalGradient(0f to page, .8f to page.copy(alpha = .25f))))
    }
}

/** A title's name and facts, beside its poster. A season or an episode names its show, which [open] opens. [more]: under them. */
@Composable
internal fun TitleHead(video: Video, open: ((Video) -> Unit)?, link: Modifier = Modifier, poster: @Composable (Modifier) -> Unit, more: @Composable ColumnScope.() -> Unit = {}) =
    Row(horizontalArrangement = Arrangement.spacedBy(14.dp), verticalAlignment = Alignment.Bottom) {
        if (video.posterId != null) poster(Modifier.width(110.dp))
        Column(Modifier.weight(1f), Arrangement.spacedBy(6.dp)) {
            video.seriesTitle?.let { show -> Text(show, video.seriesId?.takeIf { open != null }?.let { id -> link.clickable(role = Role.Button) { open?.invoke(Video(id = id, title = show, kind = "series")) } } ?: Modifier, color = MaterialTheme.colorScheme.primary, style = MaterialTheme.typography.titleSmall) }
            Text(video.title, style = MaterialTheme.typography.headlineSmall)
            if (video.facts.isNotEmpty()) Text(video.facts, color = MaterialTheme.colorScheme.onSurfaceVariant)
            if (!video.genres.isNullOrEmpty()) Text(video.genres.joinToString(", "), style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
            more()
        }
    }

private val CIRCLE = 44.dp

/** Something to do with a title. [on]: whether it is marked so; null for what isn't a mark. */
private class Act(val label: String, val icon: ImageVector, val on: Boolean?, val act: () -> Unit)

/** A title's marks and ratings, side by side: each an icon over its name. Marking a show or season marks
 *  every episode, so that asks first. [signal]: how the profile rated it. [focus]: where a remote can go; true for where it starts.
 *  [adding]: the dialog that puts it in a playlist, given what closes that. */
@Composable
internal fun TitleActs(video: Video, signal: String?, enabled: Boolean, mark: (played: Boolean?, favorite: Boolean?) -> Unit, rate: (String?) -> Unit, focus: @Composable (Boolean) -> Modifier = { Modifier },
                       adding: @Composable (() -> Unit) -> Unit) {
    var asking by remember { mutableStateOf<Boolean?>(null) }
    var add by remember { mutableStateOf(false) }
    val played = video.userState?.played == true
    val favorite = video.userState?.isFavorite == true
    val whole = video.kind == "series" || video.kind == "season"
    val acts = buildList {
        // A show whose files are all gone has nothing to mark.
        if (!whole || video.unwatchedEpisodes != null) add(Act("Watched", Icons.check, played) { if (whole) asking = !played else mark(!played, null) })
        if (video.kind != "season") add(Act("Favourite", Icons.star, favorite) { mark(null, !favorite) })
        if (video.kind == "movie" || video.kind == "series") SIGNALS.forEach { (id, label) -> add(Act(label, Icons.signals.getValue(id), signal == id) { rate(id.takeIf { signal != id }) }) }
        if (video.available != false && video.libraryId != null) add(Act("Playlist", Icons.playlist, null) { add = true })
    }
    BoxWithConstraints {
        val each = minOf(76.dp, maxWidth / acts.size)
        // The first circle starts where the page's words do.
        Row(Modifier.offset(x = -minOf(LocalMargin.current, (each - CIRCLE) / 2))) { acts.forEach { one ->
            val on = one.on == true
            val press = if (one.on == null) Modifier.clickable(enabled, role = Role.Button, onClick = one.act) else Modifier.selectable(on, enabled, Role.Checkbox, one.act)
            Column(Modifier.width(each).then(focus(false)).clip(RoundedCornerShape(12.dp)).then(press).padding(vertical = 6.dp),
                horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(6.dp)) {
                Box(Modifier.size(CIRCLE).clip(CircleShape).background(if (on) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.surface), Alignment.Center) {
                    Icon(one.icon, null, tint = if (on) MaterialTheme.colorScheme.onPrimary else MaterialTheme.colorScheme.onSurface)
                }
                Text(one.label, style = MaterialTheme.typography.labelSmall, color = if (on) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurfaceVariant, textAlign = TextAlign.Center)
            }
        } }
    }
    if (add) adding { add = false }
    asking?.let { all ->
        AlertDialog({ asking = null }, { TextButton({ asking = null; mark(all, null) }, focus(false)) { Text(if (all) "Mark watched" else "Mark unwatched") } },
            dismissButton = { TextButton({ asking = null }, focus(true)) { Text("Cancel") } },
            title = { Text("Mark all of “${video.title}” as ${if (all) "watched" else "unwatched"}?") },
            text = { Text(if (all) "Every episode gets a tick, also the ones you haven’t seen." else "Every episode loses its tick and starts from the beginning.") })
    }
}
