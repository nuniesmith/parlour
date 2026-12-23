import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.DragInteraction
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.*
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.CancellationException
import parlour.api.*
import platform.Foundation.*

/** What the [open] episode says (P2.0-2). A page of its own, so that it scrolls
 *  freely with the player under it. [found]: the passage a search found,
 *  marked until something is played. */
internal class TranscriptPage(val open: EpisodePage, wanted: String? = null, found: Int? = null) {
    val ready = open.episode.transcripts.orEmpty().filter { it.ready }
    var chosen by mutableStateOf(ready.pick(wanted, NSLocale.preferredLanguages.map { it.toString() })?.id)
        private set
    var passages by mutableStateOf<List<Passage>?>(null)
    var found by mutableStateOf(found)
    /** Keep the passage being spoken in sight, until a scroll by hand. */
    var follow by mutableStateOf(true)
    /** The first scroll to the marked passage is done. */
    var landed = false

    fun choose(id: String) {
        if (id == chosen) return
        chosen = id; passages = null; found = null; landed = false
    }
}

private fun languageName(tag: String?) = tag?.let { NSLocale.currentLocale.displayNameForKey(NSLocaleIdentifier, it) ?: it } ?: "Unknown language"

/** [player]: only while it has this episode. [play] starts from a place, or
 *  where the episode was left. */
@OptIn(ExperimentalFoundationApi::class)
internal fun LazyListScope.transcript(api: Phone, page: TranscriptPage, list: LazyListState, player: BookPlayer?, enabled: Boolean, play: (Long?) -> Unit) {
    val passages = page.passages
    val resume = page.open.episode.asBook().resumePosition
    fun marked(): Int = page.found ?: passages?.spokenAt(player?.position ?: resume.takeIf { it > 0 } ?: -1) ?: -1
    fun start(from: Long?) { page.found = null; page.follow = true; play(from) }
    stickyHeader(key = "transcript") {
        var tries by remember { mutableStateOf(0) }
        var failed by remember { mutableStateOf(false) }
        LaunchedEffect(page, page.chosen, tries) {
            failed = false
            val id = page.chosen
            if (id != null && page.passages == null) try { page.passages = api.transcript(id) }
            catch (e: CancellationException) { throw e }
            catch (_: Exception) { failed = true }
        }
        LaunchedEffect(page) { list.interactionSource.interactions.collect { if (it is DragInteraction.Start) page.follow = false } }
        val now = marked()
        LaunchedEffect(page, now, page.follow, passages) {
            if (now < 0 || passages == null || page.landed && (page.found != null || !page.follow)) return@LaunchedEffect
            // Below this header, which is the list's first item.
            val above = -list.layoutInfo.viewportSize.height / 3
            if (page.landed) list.animateScrollToItem(now + 1, above) else list.scrollToItem(now + 1, above)
            page.landed = true
        }
        Column(Modifier.fillMaxWidth().background(MaterialTheme.colorScheme.background).padding(bottom = 8.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
            Text("Transcript", style = MaterialTheme.typography.headlineSmall)
            Text(page.open.episode.title, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1, overflow = TextOverflow.Ellipsis)
            FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                val at = page.found?.let { passages?.getOrNull(it)?.startMs }
                if (player == null || at != null) Button({ start(at) }, enabled = enabled) {
                    Text(if (at != null) "Play from ${clockTime(at)}" else if (resume > 0) "Resume at ${clockTime(resume)}" else "Play")
                }
                if (page.ready.size > 1) {
                    val language = languageName(page.ready.first { it.id == page.chosen }.language)
                    Picker(language, page.ready.map { languageName(it.language) to { page.choose(it.id) } }, spoken = "Language: $language")
                }
                if (player != null && passages.orEmpty().any { it.startMs != null }) {
                    val following = page.follow && page.found == null
                    FilterChip(following, { page.found = null; page.follow = !following }, { Text("Follow playback") })
                }
            }
            if (failed) Retry("Could not load the transcript.") { tries++ }
            else if (passages == null) LinearProgressIndicator(Modifier.fillMaxWidth())
        }
    }
    itemsIndexed(passages.orEmpty()) { i, passage ->
        val here = i == marked()
        Row(Modifier.fillMaxWidth().clip(RoundedCornerShape(8.dp))
            .background(if (here) MaterialTheme.colorScheme.primary.copy(alpha = 0.16f) else MaterialTheme.colorScheme.background)
            .semantics { selected = here }.padding(horizontal = 4.dp)) {
            passage.startMs?.let { at ->
                TextButton({ start(at) }, Modifier.widthIn(min = 64.dp).semantics { contentDescription = "Play from ${clockTime(at)}" },
                    enabled = enabled, contentPadding = PaddingValues(4.dp)) { Text(clockTime(at)) }
            }
            Column(Modifier.weight(1f).padding(vertical = 12.dp, horizontal = 4.dp)) {
                passage.speaker?.takeIf { it != passages?.getOrNull(i - 1)?.speaker }?.let {
                    Text(it, style = MaterialTheme.typography.labelLarge, color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
                Text(passage.text)
            }
        }
    }
}

/** What podcasts said, among the search results. */
internal fun LazyListScope.saidInPodcasts(api: Phone, hits: List<TranscriptHit>, enabled: Boolean, open: (TranscriptHit) -> Unit) {
    if (hits.isEmpty()) return
    item { Text("Said in podcasts", style = MaterialTheme.typography.titleLarge) }
    items(hits, key = { "said ${it.episodeId}" }) { hit ->
        Row(Modifier.fillMaxWidth().clickable(enabled = enabled) { open(hit) }, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
            ShowCover(api, hit.artworkUrl, hit.showTitle, Modifier.width(56.dp))
            Column(verticalArrangement = Arrangement.spacedBy(3.dp)) {
                Text(hit.title, style = MaterialTheme.typography.titleSmall, maxLines = 2, overflow = TextOverflow.Ellipsis)
                Quiet(listOfNotNull(hit.showTitle, hit.startMs?.let { "at ${clockTime(it)}" }, hit.mentions.takeIf { it > 1 }?.let { "$it mentions" }).joinToString(" · "))
                val color = MaterialTheme.colorScheme.primary
                Text(buildAnnotatedString {
                    hit.speaker?.let { append("$it: ") }
                    hit.snippet.forEach { if (it.hit) withStyle(SpanStyle(color, fontWeight = FontWeight.Bold)) { append(it.text) } else append(it.text) }
                })
            }
        }
    }
}

/** Where the feed says a listener can support the show (P2.0-3, D52). */
@Composable
internal fun SupportLinks(links: List<FundingLink>) = Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
    Text("Support this show", style = MaterialTheme.typography.titleMedium)
    val color = MaterialTheme.colorScheme.primary
    links.forEach { link -> Text(buildAnnotatedString {
        withLink(LinkAnnotation.Url(link.url, TextLinkStyles(SpanStyle(color)))) { append(link.text ?: link.site) }
        if (link.text != null) append("  ${link.site}")
    }, color = MaterialTheme.colorScheme.onSurfaceVariant) }
}
