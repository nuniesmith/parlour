package org.parlour.phone

import BookPlayer
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.focusable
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
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.*
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import asBook
import clockTime
import kotlinx.coroutines.CancellationException
import parlour.api.*
import pick
import resumePosition
import site
import spokenAt
import java.util.Locale

/** What an episode says (P2.0-2), over the [open] episode's own page.
 *  [found]: the passage a search found, marked until something is played. */
@Stable
internal class TranscriptPage(val open: EpisodePage, wanted: String? = null, found: Int? = null) {
    val ready = open.episode.transcripts.orEmpty().filter { it.ready }
    var chosen by mutableStateOf(ready.pick(wanted, android.os.LocaleList.getDefault().toLanguageTags().split(','))?.id)
        private set
    var passages by mutableStateOf<List<Passage>?>(null)
    var found by mutableStateOf(found)
    /** Keep the passage being spoken in sight, until someone looks elsewhere. */
    var follow by mutableStateOf(true)
    /** The first scroll to the marked passage is done. */
    var landed = false
    /** The passage the remote is on, and the one it should go to. */
    var at: Int? = null
    var aim by mutableStateOf<Int?>(null)

    val resume get() = open.episode.asBook().resumePosition

    /** The passage to mark, or -1. */
    fun marked(player: BookPlayer?) = found ?: passages?.spokenAt(player?.position ?: resume.takeIf { it > 0 } ?: -1) ?: -1

    fun choose(id: String) {
        if (id == chosen) return
        chosen = id; passages = null; found = null; landed = false
    }
}

private fun languageName(tag: String?) = tag?.let { Locale.forLanguageTag(it.replace('_', '-')).displayName.ifEmpty { it } } ?: "Unknown language"

/** Stays above the list: pinned inside it, it would cover the passage a remote
 *  steps up to. [player]: only while it has this episode. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun TranscriptHead(api: Connection, page: TranscriptPage, list: LazyListState, player: BookPlayer?, enabled: Boolean, play: (Long?) -> Unit) {
    val passages = page.passages
    var tries by remember { mutableIntStateOf(0) }
    var failed by remember { mutableStateOf(false) }
    LaunchedEffect(page, page.chosen, tries) {
        failed = false
        val id = page.chosen
        if (id != null && page.passages == null) try { page.passages = api.phone.transcript(id) }
        catch (e: CancellationException) { throw e }
        catch (_: Exception) { failed = true }
    }
    // The page outlives the player, and resumes from the last saved place.
    LaunchedEffect(player?.book) { player?.book?.progress?.let { page.open.episode = page.open.episode.copy(progress = it) } }
    LaunchedEffect(page) { list.interactionSource.interactions.collect { if (it is DragInteraction.Start) page.follow = false } }
    val now = page.marked(player)
    LaunchedEffect(page, now, page.follow, passages) {
        if (now < 0 || passages == null || page.landed && (page.found != null || !page.follow)) return@LaunchedEffect
        val above = -list.layoutInfo.viewportSize.height / 3
        val arriving = !page.landed
        if (arriving) list.scrollToItem(now, above) else list.animateScrollToItem(now, above)
        page.landed = true
        // The remote goes along, unless it is on something else.
        if (isTv && page.at != now && (arriving || page.at != null)) page.aim = now
    }
    Column(Modifier.fillMaxWidth().padding(bottom = 8.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
        Text("Transcript", style = MaterialTheme.typography.headlineSmall)
        Quiet(page.open.episode.title, 1)
        FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            val at = page.found?.let { passages?.getOrNull(it)?.startMs }
            if (player == null || at != null) Button({ page.found = null; page.follow = true; play(at) }, Modifier.remoteFocus(true), enabled = enabled) {
                Text(if (at != null) "Play from ${clockTime(at)}" else if (page.resume > 0) "Resume at ${clockTime(page.resume)}" else "Play")
            }
            if (page.ready.size > 1) {
                val names = page.ready.map { languageName(it.language) }
                val chosen = page.ready.indexOfFirst { it.id == page.chosen }
                Picker("Language: ${names[chosen]}", "Language", names, chosen) { page.choose(page.ready[it].id) }
            }
            if (player != null && passages.orEmpty().any { it.startMs != null }) {
                val following = page.follow && page.found == null
                FilterChip(following, { page.found = null; page.follow = !following }, { Text("Follow playback") }, Modifier.remoteFocus())
            }
        }
        if (failed) Retry("Could not load the transcript.") { tries++ }
        else if (passages == null) LinearProgressIndicator(Modifier.fillMaxWidth())
    }
}

/** [play] starts from a place. */
internal fun LazyListScope.transcript(page: TranscriptPage, player: BookPlayer?, enabled: Boolean, play: (Long) -> Unit) {
    val passages = page.passages.orEmpty()
    itemsIndexed(passages) { i, passage ->
        val here = i == page.marked(player)
        val at = passage.startMs
        fun start() { if (at != null) { page.found = null; page.follow = true; play(at) } }
        // A remote presses the passage itself; on a phone a stray tap shouldn't move the place.
        val remote = if (!isTv) Modifier else Modifier.onFocusChanged {
            if (it.hasFocus) {
                page.at = i
                if (page.aim == i) page.aim = null
                else if (i != page.marked(player)) page.follow = false
            } else if (page.at == i) page.at = null
        }.remoteFocus(page.aim == i).then(if (at == null) Modifier.focusable() else Modifier.clickable(enabled = enabled, onClickLabel = "Play from ${clockTime(at)}") { start() })
        Row(Modifier.fillMaxWidth().then(remote).clip(RoundedCornerShape(8.dp))
            .background(if (here) MaterialTheme.colorScheme.primary.copy(alpha = 0.16f) else MaterialTheme.colorScheme.background)
            .semantics { selected = here }.padding(horizontal = 4.dp)) {
            if (at != null && isTv) Text(clockTime(at), Modifier.widthIn(min = 64.dp).padding(vertical = 12.dp, horizontal = 8.dp), color = MaterialTheme.colorScheme.primary)
            else if (at != null) TextButton(::start, Modifier.widthIn(min = 64.dp).semantics { contentDescription = "Play from ${clockTime(at)}" },
                enabled = enabled, contentPadding = PaddingValues(4.dp)) { Text(clockTime(at)) }
            Column(Modifier.weight(1f).padding(vertical = 12.dp, horizontal = 4.dp)) {
                passage.speaker?.takeIf { it != passages.getOrNull(i - 1)?.speaker }?.let {
                    Text(it, style = MaterialTheme.typography.labelLarge, color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
                Text(passage.text)
            }
        }
    }
}

/** What podcasts said, among the search results. */
internal fun LazyListScope.saidInPodcasts(api: Connection, page: Page, hits: List<TranscriptHit>, open: (TranscriptHit) -> Unit) {
    if (hits.isEmpty()) return
    item { Text("Said in podcasts", style = MaterialTheme.typography.titleLarge) }
    items(hits, key = { "said ${it.episodeId}" }) { hit ->
        val key = "said/${hit.episodeId}"
        Row(Modifier.fillMaxWidth().remoteFocus(page.left == key).clickable { page.left = key; open(hit) }.padding(if (isTv) 8.dp else 0.dp),
            horizontalArrangement = Arrangement.spacedBy(12.dp)) {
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
    links.forEach { link ->
        // A TV has no browser: show the address, to open somewhere else.
        if (isTv) Text(listOfNotNull(link.text, link.url.removePrefix("https://")).joinToString("  "), Modifier.remoteStop().padding(4.dp), color = MaterialTheme.colorScheme.onSurfaceVariant)
        else Text(buildAnnotatedString {
            withLink(LinkAnnotation.Url(link.url, TextLinkStyles(SpanStyle(color)))) { append(link.text ?: link.site) }
            if (link.text != null) append("  ${link.site}")
        }, color = MaterialTheme.colorScheme.onSurfaceVariant)
    }
}
