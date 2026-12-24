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

@Composable
internal fun Quiet(text: String) = Text(text, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)

/** How far a download is, and what can be done about it. */
@Composable
private fun Progress(keep: Keep, item: Kept) {
    Quiet(keep.line(item))
    keep.part(item)?.let { part -> LinearProgressIndicator({ part }, Modifier.fillMaxWidth().height(3.dp)) }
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

/** On a book's or an episode's page. */
@Composable
internal fun DownloadLine(keep: Keep, id: String, episode: Boolean, title: String, by: String, remove: (String) -> Unit) {
    val item = keep.find(id)
    if (item == null) OutlinedButton({ keep.download(id, episode, title, by) }, Modifier.fillMaxWidth()) { Text("Download to this device") }
    else Row(verticalAlignment = Alignment.CenterVertically) {
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(6.dp)) { Progress(keep, item) }
        Actions(keep, item, remove)
    }
}

/** [offline]: opened without the server, from the sign-in screen. */
internal fun LazyListScope.downloads(keep: Keep, offline: Boolean, enabled: Boolean, open: (Kept) -> Unit, remove: (String) -> Unit) {
    if (offline) item { Quiet("You are listening without the server. Your place is kept on this device and sent when you next sign in.") }
    if (keep.kept.isEmpty()) item { Text("Nothing downloaded. Open an audiobook or a podcast episode and choose Download.") }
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
