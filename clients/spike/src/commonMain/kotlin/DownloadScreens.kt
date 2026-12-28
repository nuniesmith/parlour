import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.*
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import parlour.api.Edition
import parlour.api.Video

@Composable
internal fun Quiet(text: String) = Text(text, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)

/** How far a download is, and what can be done about it. */
@Composable
private fun Progress(keep: Keep, item: Kept) {
    Quiet(keep.line(item))
    if (item.copy != null && item.copy.pictures > 0) Quiet("Some of its subtitles are pictures, which can’t be kept.")
    if (keep.lacksCaptions(item)) Quiet("Some of its subtitles could not be downloaded.")
    if (item.wanted && keep.waitsForWifi(item.id)) TextButton({ keep.anyway(item.id) }) { Text("Download now anyway") }
    else keep.part(item)?.let { part -> LinearProgressIndicator({ part }, Modifier.fillMaxWidth().height(3.dp)) }
}

@Composable
private fun Actions(keep: Keep, item: Kept, remove: (String) -> Unit) {
    fun again() = keep.download(item.id, item.episode, item.title, item.by)
    @Composable fun action(name: String, act: () -> Unit) =
        TextButton(act, Modifier.semantics { contentDescription = "$name ${item.title}" }) { Text(name) }
    if (item.wanted) action("Cancel") { keep.cancel(item.id) }
    else {
        if (item.copy == null) action("Try again", ::again) else if (keep.hasNewer(item.id)) action("Update", ::again)
        action("Remove") { remove(item.id) }
    }
}

/** On a title's page. [episode]: a podcast's. [video]: a film, or an episode of a show. [album]: of music. */
@Composable
internal fun DownloadLine(keep: Keep, id: String, episode: Boolean, title: String, by: String, remove: (String) -> Unit, video: Boolean = false, album: Boolean = false, edition: Edition? = null) {
    val item = keep.find(id)
    if (item == null) Column {
        SideButton({ keep.download(id, episode, title, by, video, album, edition) }, Modifier.fillMaxWidth()) { Text("Download to this device") }
        keep.note(id)?.let { Quiet(it) }
    }
    else Row(verticalAlignment = Alignment.CenterVertically) {
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(6.dp)) { Progress(keep, item) }
        Actions(keep, item, remove)
    }
}

/** On a show's page. Says of each episode it chose what became of it. */
@Composable
internal fun NextDownloads(keep: Keep, series: Video) = Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
    SideButton({ keep.downloadNext(series) }, Modifier.fillMaxWidth()) { Text("Download next 3 episodes") }
    keep.note(series.id)?.let { Quiet(it) }
    keep.chosen[series.id].orEmpty().forEach { episode ->
        val item = keep.find(episode.id)
        val note = keep.note(episode.id)
        // One removed since has neither.
        if (item != null || note != null) Column {
            Text(episode.keptTitle, style = MaterialTheme.typography.bodyMedium)
            if (item != null) Progress(keep, item) else Quiet(note!!)
        }
    }
}

/** [offline]: opened without the server, from the sign-in screen. */
internal fun LazyListScope.downloads(keep: Keep, offline: Boolean, enabled: Boolean, open: (Kept) -> Unit, remove: (String) -> Unit) {
    if (offline) item { Quiet("You are using Parlour without the server. Your place is kept on this device and sent when you next sign in.") }
    if (keep.damaged) item { Quiet("The list of downloads on this device was damaged, so the downloads were removed. Download them again.") }
    if (keep.kept.isEmpty()) item { Text("Nothing downloaded. Open a title and choose Download.") }
    items(keep.kept, key = { it.id }) { item ->
        Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
            Column(Modifier.weight(1f).clickable(enabled = enabled && (item.copy != null || !offline)) { open(item) }.padding(vertical = 6.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                Text(item.title, maxLines = 3, overflow = TextOverflow.Ellipsis)
                if (item.by.isNotEmpty()) Quiet(item.by)
                Progress(keep, item)
            }
            Actions(keep, item, remove)
        }
    }
    val total = keep.kept.sumOf { it.copy?.bytes ?: 0 }
    if (total > 0) item { Quiet("${size(total)} on this device") }
}
