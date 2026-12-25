package org.parlour.phone

import ALWAYS_SHOWN
import MOST_GENRES
import Personal
import RAIL_LABELS
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.unit.dp
import kotlinx.serialization.json.put
import parlour.api.HomeRail
import Preference
import shifted

/** The web's colours, by a name to read aloud. */
private val COLORS = listOf("#7c5cbf" to "Purple", "#2f7fc4" to "Blue", "#3d9970" to "Green", "#c4512f" to "Orange",
    "#b03a6b" to "Pink", "#8a6d2f" to "Gold", "#4d8091" to "Teal")

/** Starting tastes, while there is too little watched to go on. */
@OptIn(ExperimentalLayoutApi::class)
internal fun LazyListScope.genrePicks(personal: Personal, change: (suspend () -> Unit) -> Unit) {
    if (personal.genres.isEmpty()) return
    item(key = "genres") { Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
        Text("What do you like to watch?", style = MaterialTheme.typography.titleLarge)
        Quiet("Choose up to $MOST_GENRES genres to get started.")
        val full = personal.genres.count { it.selected } >= MOST_GENRES
        FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) { personal.genres.forEach { pick ->
            FilterChip(pick.selected, { change { personal.toggle(pick.genre) } }, { Text(pick.genre) }, Modifier.remoteFocus(), enabled = pick.selected || !full)
        } }
    } }
}

/** A text setting, saved with its own button. */
@Composable
private fun Setting(label: String, saved: String, longest: Int, optional: Boolean, save: (String) -> Unit) {
    var typed by remember(saved) { mutableStateOf(saved) }
    val focus = LocalFocusManager.current
    val ready = typed.trim() != saved && (optional || typed.isNotBlank())
    fun done() { if (!isTv) focus.clearFocus(); if (ready) save(typed.trim()) }
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        OutlinedTextField(typed, { typed = it.take(longest) }, Modifier.weight(1f).remoteField().remoteFocus(), label = { Text(label) }, singleLine = true,
            keyboardOptions = KeyboardOptions(autoCorrectEnabled = false, imeAction = ImeAction.Done), keyboardActions = KeyboardActions(onDone = { done() }))
        TextButton(::done, Modifier.remoteFocus().semantics { contentDescription = "Save ${label.lowercase()}" }, enabled = isTv || ready) { Text("Save") }
    }
}

/** [start]: the remote begins on the first one. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun Options(chosen: String?, choices: List<Pair<String, String>>, start: Boolean = false, choose: (String) -> Unit) =
    FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        choices.forEachIndexed { i, (id, label) ->
            FilterChip(chosen == id, { if (chosen != id) choose(id) }, { Text(label) }, Modifier.remoteFocus(start && i == 0))
        }
    }

/** [part]: the one a phone's page is about; a TV shows them all.
 *  The profile's settings. The server keeps them, so every device follows.
 *  On a TV nothing turns itself off, or the remote would lose its place. */
@OptIn(ExperimentalLayoutApi::class)
internal fun LazyListScope.preferences(page: Page, personal: Personal, part: Preference?, change: (suspend () -> Unit) -> Unit) {
    val viewer = personal.viewer
    item { Quiet("For ${viewer.name}, on every device.") }
    if (part == null || part == Preference.PLAYBACK) item(key = "playback") { Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        if (part == null) Text("Playback", style = MaterialTheme.typography.titleLarge)
        Text("Intros, recaps and credits")
        Options(viewer.segmentSkip, listOf("button" to "Show a Skip button", "auto" to "Skip automatically", "off" to "Don't offer to skip"), page.left == null) {
            change { personal.save { put("segment_skip", it) } }
        }
        // Only once: scrolling back up shouldn't pull the remote here.
        LaunchedEffect(Unit) { page.left = "started" }
        // The whole row, or the remote would pass by a switch at the far side.
        Row(Modifier.fillMaxWidth().remoteFocus().toggleable(viewer.autoplayNext == true, role = Role.Switch) { change { personal.save { put("autoplay_next", it) } } }
            .padding(if (isTv) 8.dp else 0.dp), verticalAlignment = Alignment.CenterVertically) {
            Text("Play the next episode after a countdown", Modifier.weight(1f))
            Switch(viewer.autoplayNext == true, null)
        }
        Setting("Audio language", viewer.audioLang.orEmpty(), 8, true) { change { personal.language("audio_lang", it) } }
        Quiet("Such as en. Blank plays the file's default.")
    } }
    if (part == null || part == Preference.SUBTITLES) item(key = "subtitles") { Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        if (part == null) Text("Subtitles", style = MaterialTheme.typography.titleLarge)
        Options(viewer.subtitleMode, listOf("auto" to "Auto", "always" to "Always on", "never" to "Never")) {
            change { personal.save { put("subtitle_mode", it) } }
        }
        Quiet("Auto shows forced subtitles, or those in your language.")
        Setting("Subtitle language", viewer.subtitleLang.orEmpty(), 8, true) { change { personal.language("subtitle_lang", it) } }
    } }
    if (part == null || part == Preference.PROFILE) item(key = "profile") { Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        if (part == null) Text("Profile", style = MaterialTheme.typography.titleLarge)
        Setting("Profile name", viewer.name, 40, false) { change { personal.save { put("name", it) } } }
        FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp)) { COLORS.forEach { (color, name) ->
            val chosen = viewer.avatarColor == color
            Box(Modifier.remoteFocus().padding(if (isTv) 5.dp else 0.dp).size(40.dp).clip(CircleShape).background(Color(0xff000000 or color.drop(1).toLong(16)))
                .border(3.dp, if (chosen) Color.White else Color.Transparent, CircleShape)
                .semantics { contentDescription = name; selected = chosen }
                .clickable(enabled = isTv || !chosen) { if (!chosen) change { personal.save { put("avatar_color", color) } } })
        } }
        Quiet("Change the PIN on the web.")
    } }
    if (part != null && part != Preference.HOME) return
    val rails = viewer.homeRails.orEmpty()
    item(key = "home") { Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
        if (part == null) Text("Home Screen", style = MaterialTheme.typography.titleLarge)
        Quiet("The rows on Home and their order. The audiobook rows also order an audiobooks library. " + if (isTv) "This app always shows your libraries at the top." else "Your libraries are under Search too.")
    } }
    itemsIndexed(rails, key = { _, rail -> "rail-${rail.id}" }) { index, rail ->
        val name = RAIL_LABELS[rail.id] ?: rail.id
        Row(verticalAlignment = Alignment.CenterVertically) {
            val optional = rail.id != ALWAYS_SHOWN
            Row(Modifier.weight(1f).remoteFocus().toggleable(rail.visible, optional, Role.Switch) { shown -> change { personal.arrange(rails.map { if (it.id == rail.id) it.copy(visible = shown) else it }) } }
                .padding(if (isTv) 8.dp else 0.dp), verticalAlignment = Alignment.CenterVertically) {
                Switch(rail.visible, null, enabled = optional)
                Text(name + if (optional) "" else " (always shown)", Modifier.padding(start = 12.dp))
            }
            listOf(Triple("↑", "up", -1), Triple("↓", "down", 1)).forEach { (arrow, way, by) ->
                val room = index + by in rails.indices
                TextButton({ if (room) change { personal.arrange(rails.shifted(index, by)) } }, Modifier.remoteFocus().semantics { contentDescription = "Move $name $way" },
                    enabled = isTv || room) { Text(arrow) }
            }
        }
    }
    item(key = "reset") {
        OutlinedButton({ change { personal.arrange(RAIL_LABELS.keys.map { HomeRail(it, true) }) } }, Modifier.remoteFocus()) { Text("Reset Home to default") }
    }
}
