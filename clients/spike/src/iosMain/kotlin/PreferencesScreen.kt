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

/** The web's colours, by a name to read aloud. */
private val COLORS = listOf("#7c5cbf" to "Purple", "#2f7fc4" to "Blue", "#3d9970" to "Green", "#c4512f" to "Orange",
    "#b03a6b" to "Pink", "#8a6d2f" to "Gold", "#4d8091" to "Teal")

/** Starting tastes, while there is too little watched to go on. */
internal fun LazyListScope.genrePicks(personal: Personal, enabled: Boolean, change: (suspend () -> Unit) -> Unit) {
    if (personal.genres.isEmpty()) return
    item(key = "genres") { Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
        Text("What do you like to watch?", style = MaterialTheme.typography.titleLarge)
        Quiet("Choose up to $MOST_GENRES genres to get started.")
        val full = personal.genres.count { it.selected } >= MOST_GENRES
        FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) { personal.genres.forEach { pick ->
            FilterChip(pick.selected, { change { personal.toggle(pick.genre) } }, { Text(pick.genre) }, enabled = enabled && (pick.selected || !full))
        } }
    } }
}

/** A text setting, saved with its own button. */
@Composable
private fun Setting(label: String, saved: String, longest: Int, enabled: Boolean, optional: Boolean, save: (String) -> Unit) {
    var typed by remember(saved) { mutableStateOf(saved) }
    val focus = LocalFocusManager.current
    val ready = enabled && typed.trim() != saved && (optional || typed.isNotBlank())
    fun done() { focus.clearFocus(); if (ready) save(typed.trim()) }
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        OutlinedTextField(typed, { typed = it.take(longest) }, Modifier.weight(1f), label = { Text(label) }, singleLine = true,
            keyboardOptions = KeyboardOptions(autoCorrectEnabled = false, imeAction = ImeAction.Done), keyboardActions = KeyboardActions(onDone = { done() }))
        TextButton(::done, Modifier.semantics { contentDescription = "Save ${label.lowercase()}" }, enabled = ready) { Text("Save") }
    }
}

@Composable
private fun Choice(chosen: String?, choices: List<Pair<String, String>>, enabled: Boolean, choose: (String) -> Unit) =
    FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        choices.forEach { (id, label) -> FilterChip(chosen == id, { if (chosen != id) choose(id) }, { Text(label) }, enabled = enabled) }
    }

/** The profile's settings. The server keeps them, so every device follows. */
internal fun LazyListScope.preferences(personal: Personal, part: Preference, enabled: Boolean, change: (suspend () -> Unit) -> Unit) {
    val viewer = personal.viewer
    item { Quiet("For ${viewer.name}, on every device.") }
    if (part == Preference.PLAYBACK) item(key = "playback") { Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Text("Intros, recaps and credits")
        Choice(viewer.segmentSkip, listOf("button" to "Show a Skip button", "auto" to "Skip automatically", "off" to "Don't offer to skip"), enabled) {
            change { personal.save { put("segment_skip", it) } }
        }
        Row(Modifier.toggleable(viewer.autoplayNext == true, enabled, Role.Switch) { change { personal.save { put("autoplay_next", it) } } }, verticalAlignment = Alignment.CenterVertically) {
            Text("Play the next episode after a countdown", Modifier.weight(1f))
            Switch(viewer.autoplayNext == true, null, enabled = enabled)
        }
        Setting("Audio language", viewer.audioLang.orEmpty(), 8, enabled, true) { change { personal.language("audio_lang", it) } }
        Quiet("Such as en. Blank plays the file's default.")
    } }
    if (part == Preference.SUBTITLES) item(key = "subtitles") { Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Choice(viewer.subtitleMode, listOf("auto" to "Auto", "always" to "Always on", "never" to "Never"), enabled) {
            change { personal.save { put("subtitle_mode", it) } }
        }
        Quiet("Auto shows forced subtitles, or those in your language.")
        Setting("Subtitle language", viewer.subtitleLang.orEmpty(), 8, enabled, true) { change { personal.language("subtitle_lang", it) } }
    } }
    if (part == Preference.PROFILE) item(key = "profile") { Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Setting("Profile name", viewer.name, 40, enabled, false) { change { personal.save { put("name", it) } } }
        Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) { COLORS.forEach { (color, name) ->
            val chosen = viewer.avatarColor == color
            Box(Modifier.size(40.dp).clip(CircleShape).background(Color(0xff000000 or color.drop(1).toLong(16)))
                .border(3.dp, if (chosen) Color.White else Color.Transparent, CircleShape)
                .semantics { contentDescription = name; selected = chosen }
                .clickable(enabled = enabled && !chosen) { change { personal.save { put("avatar_color", color) } } })
        } }
        Quiet("Change the PIN on the web.")
    } }
    if (part != Preference.HOME) return
    val rails = viewer.homeRails.orEmpty()
    item(key = "home") { Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
        Quiet("The rows on Home and their order. The audiobook rows also order an audiobooks library. Your libraries are under Search too.")
    } }
    itemsIndexed(rails, key = { _, rail -> "rail-${rail.id}" }) { index, rail ->
        val name = RAIL_LABELS[rail.id] ?: rail.id
        Row(verticalAlignment = Alignment.CenterVertically) {
            val optional = enabled && rail.id != ALWAYS_SHOWN
            Row(Modifier.weight(1f).toggleable(rail.visible, optional, Role.Switch) { shown -> change { personal.arrange(rails.map { if (it.id == rail.id) it.copy(visible = shown) else it }) } }, verticalAlignment = Alignment.CenterVertically) {
                Switch(rail.visible, null, enabled = optional)
                Text(name + if (rail.id == ALWAYS_SHOWN) " (always shown)" else "", Modifier.padding(start = 12.dp))
            }
            listOf(Triple("↑", "up", -1), Triple("↓", "down", 1)).forEach { (arrow, way, by) ->
                TextButton({ change { personal.arrange(rails.shifted(index, by)) } }, Modifier.semantics { contentDescription = "Move $name $way" },
                    enabled = enabled && index + by in rails.indices) { Text(arrow) }
            }
        }
    }
    item(key = "reset") { OutlinedButton({ change { personal.arrange(RAIL_LABELS.keys.map { parlour.api.HomeRail(it, true) }) } }, enabled = enabled) { Text("Reset Home to default") } }
}
