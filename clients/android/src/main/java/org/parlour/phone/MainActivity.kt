package org.parlour.phone

import BookLibrary
import BookPage
import LyricsPage
import android.os.Bundle
import Asking
import BoostPage
import Boosts
import PAGE_GAP
import Payee
import PaymentsPage
import PersonPage
import FilmsPage
import Profiles
import Purse
import SideButton
import boost
import keptAs
import parlourShapes
import payee
import payments
import Kept
import Likes
import OtherProfile
import MusicFilter
import MusicLibrary
import Owner
import Personal
import RecentSearches
import downloads
import RAIL_LABELS
import Backdrop
import Dragged
import Icons
import HomeHead
import LibraryTiles
import LocalMargin
import LetterIndex
import SettingsRow
import Tab
import TabBar
import TitleView
import parlourColors
import parlourType
import settings
import tabs
import asBook
import edition
import rails
import shelves
import related
import underPicture
import upNext
import widePicture
import withOthers
import OnNowTile
import Places
import Pulled
import Remote
import Returning
import TvBar
import Following
import onTv
import televisions
import opened
import rememberOnNow
import title
import Wish
import androidx.activity.ComponentActivity
import androidx.activity.compose.BackHandler
import androidx.activity.compose.setContent
import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.*
import androidx.compose.ui.input.key.*
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.repeatOnLifecycle
import kotlinx.coroutines.*
import kotlinx.serialization.json.*
import parlour.api.*
import java.io.IOException

internal val isTv = BuildConfig.FLAVOR == "tv"

@Composable internal fun Modifier.remoteField(): Modifier {
    if (!isTv) return this
    val focus = LocalFocusManager.current
    return onPreviewKeyEvent {
        if (it.type != KeyEventType.KeyDown) false else when (it.key) {
            Key.DirectionDown -> focus.moveFocus(FocusDirection.Down)
            Key.DirectionUp -> focus.moveFocus(FocusDirection.Up)
            else -> false
        }
    }
}

@Composable
internal fun Modifier.remoteFocus(initial: Boolean = false): Modifier {
    if (!isTv) return this
    val target = remember { FocusRequester() }
    var focused by remember { mutableStateOf(false) }
    LaunchedEffect(initial) { if (initial) target.requestFocus() }
    return focusRequester(target).onFocusChanged { focused = it.hasFocus }
        .border(3.dp, if (focused) parlourColors.primary else Color.Transparent, RoundedCornerShape(10.dp))
}

class MainActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val accounts = Accounts(this)
        setContent { ParlourPhone(accounts, Listening.of(this)) }
    }
}

@Composable
internal fun ParlourPhone(accounts: Accounts, listening: Listening,
                          // A TV has no keyboard to paste a wallet address with, and anyone in the room could spend.
                          purse: Purse? = LocalContext.current.let { remember { if (isTv) null else PhonePurse(it.applicationContext) } }) {
    MaterialTheme(colorScheme = parlourColors, shapes = parlourShapes, typography = if (isTv) MaterialTheme.typography else parlourType) {
        Surface(Modifier.fillMaxSize(), color = MaterialTheme.colorScheme.background) {
            Phone(accounts, listening, purse)
        }
    }
}

@Composable
private fun Phone(accounts: Accounts, listening: Listening, purse: Purse?) {
    val scope = rememberCoroutineScope()
    var job by remember { mutableStateOf<Job?>(null) }
    var error by remember { mutableStateOf<String?>(null) }
    var address by remember { mutableStateOf("") }
    var username by remember { mutableStateOf("") }
    var password by remember { mutableStateOf("") }
    var pin by remember { mutableStateOf("") }
    var api by remember { mutableStateOf<Connection?>(null) }
    var profiles by remember { mutableStateOf<List<Viewer>?>(null) }
    var selected by remember { mutableStateOf<Viewer?>(null) }
    val pages = remember { mutableStateListOf<Page>() }
    var playing by remember { mutableStateOf<Video?>(null) }
    /** The playlist it plays from (D189). */
    var list by remember { mutableStateOf(emptyList<Video>()) }
    /** A file of the edition it plays (D158). */
    var file by remember { mutableStateOf<String?>(null) }
    /** Counts what was started, so that one title takes the place of another (D190). */
    var started by remember { mutableIntStateOf(0) }
    var saved by remember { mutableStateOf(accounts.names()) }
    var admin by remember { mutableStateOf(false) }
    var viewer by remember { mutableStateOf("") }
    val settings = LocalContext.current.let { remember { it.getSharedPreferences("settings", android.content.Context.MODE_PRIVATE) } }
    var shelves by remember { mutableStateOf<Shelves?>(null) }
    var personal by remember { mutableStateOf<Personal?>(null) }
    var likes by remember { mutableStateOf<Likes?>(null) }
    var recent by remember { mutableStateOf<RecentSearches?>(null) }
    var asking by remember { mutableStateOf<Asking?>(null) }
    var boosts by remember { mutableStateOf<Boosts?>(null) }
    var owners by remember { mutableStateOf(listening.owners()) }
    /** Whose downloads ask for a PIN. */
    var locked by remember { mutableStateOf<Owner?>(null) }
    /** The channel that was opened, while the TV screen is. */
    var tuned by remember { mutableStateOf<Channel?>(null) }
    /** On a phone, the TV it is the remote of; on a TV, what a phone finds on it (D190). */
    var remote by remember { mutableStateOf<Remote?>(null) }
    val tv = remember { TvSet() }
    /** The web admin page that is open. */
    var managing by remember { mutableStateOf<String?>(null) }

    fun request(action: suspend () -> Unit) {
        if (job != null) return
        error = null
        job = scope.launch(start = CoroutineStart.LAZY) {
            try { action() }
            catch (e: CancellationException) { throw e }
            catch (e: Exception) { error = message(e, signedIn = api != null) }
            finally { job = null }
        }
        job?.start()
    }

    fun back() {
        error = null
        pin = ""
        when {
            job != null -> job?.cancel()
            playing != null -> playing = null
            selected != null -> selected = null
            profiles != null -> { profiles = null; password = ""; if (pages.isEmpty()) api = null }
            pages.size > 1 -> pages.removeAt(pages.lastIndex)
            else -> { pages.clear(); api = null; remote = null; saved = accounts.names(); owners = listening.owners(); locked = null }
        }
    }
    fun leavePlayer() {
        playing = null
        request {
            val seen = pages.lastOrNull()
            val held = seen?.detail?.id?.takeIf { listening.keep?.find(it)?.copy != null }
            val active = if (api?.offline == true) api!! else try { accounts.connect(address).of(viewer) }
                catch (e: IOException) { if (held == null) throw e else api!! }
            if (active === api) { held?.let { seen!!.detail = active.phone.detail(it) }; return@request }
            // Another address may answer now.
            if (active.base != api?.base) { personal = personal?.let { Personal(active.phone, it.viewer) }; asking = Asking(active.phone); likes = Likes(active.phone); recent = RecentSearches(active.phone)
                remote = remote?.let { old -> Remote(active.phone, scope).also { new -> old.tv?.let(new::take) } } }
            personal?.changed()
            listening.keep?.let { listening.hold(active, it.owner) }
            api = active
            seen?.detail?.let { seen.detail = active.phone.detail(it.id) }
        }
    }
    /** Plays it in place of whatever plays. */
    fun start(video: Video, from: List<Video>, edition: String?) { listening.rest(); tuned = null; tv.shown = null; list = from; file = edition; started++; playing = video }
    fun start(channel: Channel) { listening.rest(); playing = null; tv.shown = null; started++; tuned = channel }
    suspend fun obey(order: TvOrder) {
        val phone = api!!.phone
        when (order.action) {
            "watch" -> start(phone.detail(order.itemId!!), order.playlistId?.let { phone.playlist(it) }?.items.orEmpty().mapNotNull { it.video }, order.fileId)
            "tune" -> start(phone.channel(order.channelId!!))
            "stop" -> if (playing != null) leavePlayer() else if (tuned != null) tuned = null else listening.close()
            else -> (tv.shown.takeIf { playing != null || tuned != null } ?: listening).take(order)
        }
    }
    if (isTv) {
        val context = LocalContext.current
        val life = LocalLifecycleOwner.current.lifecycle
        // Once somebody chose who is watching.
        val own = api?.takeIf { pages.isNotEmpty() && profiles == null }
        LaunchedEffect(own) { if (own != null) life.repeatOnLifecycle(Lifecycle.State.STARTED) {
            tv.obey(own.phone, tvName(context), { (playing?.onTv() ?: tuned?.onTv())?.let { tv.shown?.now() ?: it } ?: listening.now() }, ::obey)
        } }
    }
    Following(remote, pages.lastOrNull()?.tvs == true)
    // What was watched on the TV, on the pages of this phone.
    LaunchedEffect(remote?.changes) {
        if ((remote?.changes ?: 0) == 0) return@LaunchedEffect
        personal?.changed()
        val seen = pages.lastOrNull() ?: return@LaunchedEffect
        try { seen.detail?.let { seen.detail = api!!.phone.detail(it.id) } }
        catch (e: CancellationException) { throw e }
        catch (_: Exception) { /* What it showed before still stands. */ }
    }
    // Home again after something that changes its rows, once it is back in view.
    LaunchedEffect(personal, personal?.stale, pages.size == 1, playing == null) {
        val own = personal ?: return@LaunchedEffect
        if (own.stale && pages.size == 1 && playing == null) try { pages.first().browse = api!!.read("home"); own.load() }
        catch (e: CancellationException) { throw e }
        catch (_: Exception) { /* The rows from before still stand. */ }
    }
    // Sends what was heard without the server once it is back, and looks for newer downloads once.
    LaunchedEffect(personal, listening.keep) {
        val own = listening.keep?.takeIf { personal != null } ?: return@LaunchedEffect
        var checked = false
        while (true) {
            try { own.push(); if (!checked) { own.check(); checked = true } }
            catch (e: CancellationException) { throw e }
            catch (_: Exception) { /* Kept, and tried again. */ }
            delay(30_000)
        }
    }
    // The answer to a choice never came, though the server took it, or the profile was removed.
    LaunchedEffect(api?.strayed, job == null) {
        val own = api?.takeIf { it.strayed && job == null } ?: return@LaunchedEffect
        try { profiles = own.read<List<Viewer>>("profiles"); selected = null; error = OtherProfile().message }
        catch (e: CancellationException) { throw e }
        catch (_: Exception) { /* The next request finds out again. */ }
        finally { own.strayed = false }
    }
    // Requests that arrived, each time Home comes back into view.
    LaunchedEffect(asking, pages.size == 1, playing == null) {
        if (pages.size == 1 && playing == null) try { asking?.news() }
        catch (e: CancellationException) { throw e }
        catch (_: Exception) { /* The rest of Home still shows. */ }
    }
    LaunchedEffect(pages.lastOrNull(), playing == null) {
        val seen = pages.lastOrNull() ?: return@LaunchedEffect
        if (seen.related == null && playing == null && api?.offline != true) seen.detail?.let { seen.next = upNext(api!!.phone, it); seen.related = related(api!!.phone, it) }
    }
    // Watched ticks and counts, once a page is back in view after something changed them.
    LaunchedEffect(pages.lastOrNull(), personal?.changes, playing == null) {
        val seen = pages.lastOrNull() ?: return@LaunchedEffect
        val now = personal?.changes ?: return@LaunchedEffect
        if (playing != null) return@LaunchedEffect
        if (seen.shown != null && seen.shown != now) try {
            seen.detail?.takeIf { it.withOthers }?.let { seen.detail = api!!.phone.detail(it.id); seen.next = upNext(api!!.phone, it) }
            seen.library?.let { titles -> seen.opened?.let { titles.learned(api!!.phone.detail(it)) } }
        } catch (e: CancellationException) { throw e }
        catch (_: Exception) { return@LaunchedEffect /* Tried again next time. */ }
        seen.shown = now
    }
    // Home's book shelves, again each time it comes back into view.
    val home = pages.singleOrNull()?.browse
    LaunchedEffect(home, playing == null) {
        if (home?.libraries.orEmpty().any { it.kind == "audiobooks" }) try { shelves = api?.phone?.shelves() }
        catch (e: CancellationException) { throw e }
        catch (_: Exception) { /* The rest of Home still shows. */ }
    }
    Returning { personal?.changed() }
    val onNow = rememberOnNow(api?.phone, personal?.viewer?.id, personal?.changes, home, home != null && playing == null && tuned == null)
    // Its page goes with the queue, whatever closed it.
    LaunchedEffect(listening.music == null) { if (listening.music == null) pages.removeAll { it.nowPlaying || it.lyrics != null } }
    // Chapters can arrive after playing started.
    val heard = pages.lastOrNull { it.episode != null && it.heard == listening.player?.book?.id }?.episode
    LaunchedEffect(listening.player, heard?.chapters) { listening.player?.learned(heard?.chapters.orEmpty()) }
    // The pages outlive the player, and resume from where it was, whatever closed it.
    DisposableEffect(listening.player) {
        val closing = listening.player
        onDispose { closing?.run { pages.forEach { page ->
            page.book?.takeIf { it.book.id == book.id }?.let { it.book = book.copy(progress = left) }
            page.episode?.takeIf { it.episode.id == book.id }?.let { it.episode = it.episode.copy(progress = left) }
        } } }
    }
    BackHandler(job != null || profiles != null || pages.isNotEmpty()) {
        if (playing != null) leavePlayer() else back()
    }
    playing?.let { video ->
        key(started) { Watch(accounts, address, video, file, api, list, { tv.shown = it }, ::leavePlayer) }
        return
    }

    tuned?.let { channel ->
        BackHandler { tuned = null }
        key(started) { LiveWatch(api!!, channel, { tv.shown = it }) { tuned = null } }
        return
    }

    // The web's admin pages need a touch screen.
    val manage: ((String) -> Unit)? = { start: String -> managing = start }.takeIf { admin && !isTv }
    managing?.let { start ->
        Admin(api!!.base, start) { managing = null }
        return
    }

    suspend fun login(viewer: Viewer?): Login {
        val answer = accounts.at(address).read<JsonObject>("auth/devices/sign-in", buildJsonObject {
            put("username", username.trim()); put("password", password); put("label", "Parlour Android")
            viewer?.let { put("profile_id", it.id); if (it.hasPin) put("pin", pin) }
        })
        // Only this first answer names the account's role; the token's says false.
        if (viewer == null) admin = (answer["user"] as? JsonObject)?.get("is_admin")?.jsonPrimitive?.booleanOrNull == true
        return wire.decodeFromJsonElement(answer)
    }
    fun choose(chosen: Viewer) = request {
        listening.leave(address, chosen.id)
        val existing = api
        val active = (if (existing == null) {
            val signed = accounts.at(address, requireNotNull(login(chosen).token))
            accounts.save(signed, admin)
            address = signed.base
            password = ""
            signed
        } else {
            existing.bytes("profiles/${chosen.id}/select", buildJsonObject { if (chosen.hasPin) put("pin", pin) })
            existing
        }).of(chosen.id)
        // Before anything else can fail: the server is on this one now, and nothing of
        // the profile before may stay on screen, or to send from.
        pages.clear(); shelves = null; personal = null; likes = null; recent = null; asking = null; boosts = null; remote = null
        api = active
        viewer = chosen.id
        accounts.server(address)?.let { listening.hold(active, Owner(it, chosen.id, chosen.name, chosen.hasPin, address)) }
        if (chosen.hasPin && !isTv) accounts.keepPin(address, chosen.id, pin)
        val own = Personal(active.phone, active.phone.viewer())
        val first = active.read<Browse>("home")
        pin = ""
        personal = own
        likes = Likes(active.phone)
        recent = RecentSearches(active.phone)
        asking = Asking(active.phone)
        if (!isTv) remote = Remote(active.phone, scope)
        boosts = purse?.let { with -> accounts.server(address)?.let { Boosts.of(active.phone, with, it, chosen.id) } }?.also { it.startSettling() }
        pages.add(Page("Home", first))
        profiles = null
        selected = null
    }

    /** Opens [owner]'s downloads without asking the server for anything. */
    fun listenOffline(owner: Owner) = request {
        listening.leave(owner.address, owner.viewer, offline = true)
        val away = Connection(owner.address, offline = true)
        listening.hold(away, owner)
        address = owner.address; viewer = owner.viewer; admin = false; pin = ""; locked = null
        personal = null; asking = null; boosts = null; remote = null; shelves = null; likes = Likes(away.phone)
        api = away
        pages.add(Page("Downloads", downloads = true))
    }

    val page = pages.lastOrNull()
    val busy = job != null
    /** A phone's tab: nothing to go back to that its tab bar doesn't show. */
    val rooted = !isTv && (page?.browse != null || page?.tab != null)
    fun switchProfile() = request { profiles = api!!.read<List<Viewer>>("profiles") }
    /** Home is under every tab, so leaving one starts it afresh. */
    fun show(tab: Tab) {
        val active = api ?: return
        val home = pages.first()
        if (tab == Tab.HOME && pages.size == 1) scope.launch { home.scroll.animateScrollToItem(0) }
        error = null
        while (pages.size > 1) pages.removeAt(pages.lastIndex)
        when (tab) {
            Tab.HOME -> {}
            Tab.SEARCH -> pages.add(Page(tab.label, finder = active.finder(), tab = tab))
            Tab.LIVE -> home.browse?.libraries.orEmpty().first { it.kind == "livetv" }.let { pages.add(Page(it.name, live = LivePage(it.id), tab = tab)) }
            Tab.DOWNLOADS -> pages.add(Page(tab.label, downloads = true, tab = tab))
            Tab.SETTINGS -> pages.add(Page(tab.label, tab = tab))
        }
    }
    BoxWithConstraints { val behind = page?.takeIf { profiles == null }?.detail?.widePicture
    if (behind != null) artwork(api!!, behind)?.let { picture -> Backdrop(page!!.scroll) { Image(picture, null, it, contentScale = ContentScale.Crop) } }
    val safe = WindowInsets.safeDrawing
    val above = if (behind == null) 0.dp else underPicture(maxWidth, maxHeight, safe.asPaddingValues().calculateTopPadding() + 48.dp)
    // On its side, a phone's camera and buttons take some of it.
    val side = if (isTv) 0.dp else 18.dp + safe.asPaddingValues().run { maxOf(calculateLeftPadding(LayoutDirection.Ltr), calculateRightPadding(LayoutDirection.Ltr)) }
    CompositionLocalProvider(LocalMargin provides side) { Column(Modifier.windowInsetsPadding(if (isTv) safe else safe.only(WindowInsetsSides.Vertical)).imePadding()
        .padding(horizontal = if (isTv) 44.dp else 0.dp, vertical = if (isTv) 16.dp else 0.dp)) {
        Column(Modifier.padding(horizontal = side)) {
        Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.fillMaxWidth()) {
            if ((page != null || profiles != null) && !(rooted && profiles == null)) TextButton(onClick = { back() }, if (isTv) Modifier.remoteFocus() else Modifier.offset(x = (-12).dp)) { Icon(Icons.back, null, Modifier.size(20.dp)); Text("Back") }
            // A phone's pages have their own headings.
            if (isTv || page == null || profiles != null) Text("Parlour", color = MaterialTheme.colorScheme.primary, style = MaterialTheme.typography.headlineMedium,
                modifier = Modifier.weight(1f).padding(vertical = 16.dp))
            if (isTv && page != null && profiles == null && api?.offline != true) TextButton(onClick = ::switchProfile, Modifier.remoteFocus()) { Text("Profiles") }
        }
        if (busy) LinearProgressIndicator(Modifier.fillMaxWidth())
        error?.let { Text(it, color = MaterialTheme.colorScheme.error, modifier = Modifier.padding(vertical = 12.dp)) }
        }
        Column(Modifier.weight(1f).fillMaxWidth()) { if (profiles != null) {
            LazyColumn(contentPadding = PaddingValues(horizontal = side), verticalArrangement = Arrangement.spacedBy(12.dp)) {
                item { Profiles(profiles.orEmpty(), !busy, { Modifier.remoteFocus(it && !busy) }) { viewer ->
                    pin = ""; selected = viewer.takeIf { it.hasPin }
                    if (!viewer.hasPin) choose(viewer)
                } }
                selected?.let { viewer ->
                    item { OutlinedTextField(pin, { pin = it }, Modifier.fillMaxWidth().remoteField().remoteFocus(true), enabled = !busy, label = { Text("PIN for ${viewer.name}") }, singleLine = true,
                        visualTransformation = PasswordVisualTransformation(), keyboardOptions = KeyboardOptions(imeAction = ImeAction.Go), keyboardActions = KeyboardActions { if (pin.isNotEmpty()) choose(viewer) }) }
                    item { Button({ choose(viewer) }, Modifier.fillMaxWidth().remoteFocus(), enabled = !busy && pin.isNotEmpty()) { Text("Continue") } }
                }
            }
        } else if (page == null) {
            Column(Modifier.align(Alignment.CenterHorizontally).widthIn(max = if (isTv) 480.dp else androidx.compose.ui.unit.Dp.Infinity)
                .verticalScroll(rememberScrollState()).padding(horizontal = side), verticalArrangement = Arrangement.spacedBy(14.dp)) {
                if (owners.isNotEmpty()) Heading("Downloads on this device")
                owners.forEach { owner ->
                    SideButton({ if (owner.hasPin) { locked = owner; pin = ""; error = null } else listenOffline(owner) }, Modifier.fillMaxWidth(), enabled = !busy) { Text("${owner.name}’s downloads") }
                    if (locked == owner) Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        OutlinedTextField(pin, { pin = it }, Modifier.weight(1f), label = { Text("Profile PIN") }, singleLine = true, visualTransformation = PasswordVisualTransformation())
                        Button({
                            val known = accounts.pin(owner.address, owner.viewer)
                            if (known == null) error = "Sign in once with the server to use this PIN here."
                            else if (known != pin) error = "That PIN is not right."
                            else listenOffline(owner)
                        }, enabled = !busy && pin.isNotEmpty()) { Text("Open") }
                    }
                }
                if (saved.isNotEmpty()) Heading("Your servers")
                saved.forEach { name ->
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        SideButton({ request {
                            val active = accounts.connect(name)
                            val viewers = active.read<List<Viewer>>("profiles")
                            address = name; api = active; profiles = viewers; password = ""; admin = accounts.admin(name)
                        } }, Modifier.weight(1f).remoteFocus(name == saved.first()), enabled = !busy) { Text(name.removePrefix("https://")) }
                        TextButton({ request {
                            // Its downloads go with it, unless the same server is saved under another address.
                            val server = accounts.server(name)
                            accounts.forget(name)
                            if (!isTv) forgetAdmin()
                            saved = accounts.names()
                            if (server != null && saved.none { accounts.server(it) == server }) purse?.let { Boosts.forget(it, server) }
                            listening.forget(name, server.takeIf { saved.none { other -> accounts.server(other) == server } })
                            owners = listening.owners(); locked = null
                        } }, Modifier.remoteFocus(), enabled = !busy) { Text("Forget") }
                    }
                }
                val ready = !busy && address.isNotBlank() && username.isNotBlank() && password.isNotEmpty()
                fun signIn() = request { profiles = requireNotNull(login(null).profiles) }
                Heading("Connect to a server")
                OutlinedTextField(address, { address = it }, Modifier.fillMaxWidth().remoteField().remoteFocus(saved.isEmpty()), enabled = !busy,
                    label = { Text("Server address") }, placeholder = { Text("https://media.example.org") }, singleLine = true)
                OutlinedTextField(username, { username = it }, Modifier.fillMaxWidth().remoteField(), enabled = !busy,
                    label = { Text("Username") }, singleLine = true)
                OutlinedTextField(password, { password = it }, Modifier.fillMaxWidth().remoteField(), enabled = !busy,
                    label = { Text("Password") }, singleLine = true, visualTransformation = PasswordVisualTransformation(),
                    keyboardOptions = KeyboardOptions(imeAction = ImeAction.Go), keyboardActions = KeyboardActions { if (ready) signIn() })
                Button(::signIn, Modifier.fillMaxWidth().remoteFocus(), enabled = ready) { Text("Sign in") }
            }
        } else {
            val active = requireNotNull(api)
            fun openBook(id: String) = request {
                val book = active.phone.book(id)
                pages.add(Page(book.title, book = BookPage(book)))
            }
            /** Something a search found is being opened: that search is worth keeping. */
            fun chosen() {
                val query = page.finder?.answered ?: return
                scope.launch {
                    try { recent?.add(query) }
                    catch (e: CancellationException) { throw e }
                    catch (_: Exception) { /* Only a shortcut is lost. */ }
                }
            }
            fun openShow(id: String) = request {
                chosen()
                val show = active.phone.show(id)
                pages.add(Page(show.title, show = ShowPage(show)))
            }
            fun listen(open: EpisodePage, from: Long?) = listening.play(active, address, viewer, open.episode.asBook(open.chapters.orEmpty()), from, open.episode, boosts?.let { { heard, ms -> heard.payee?.let { to -> it.heard(to, ms) } } })
            /** [play]: starts it too, as Play in a show's list does. */
            fun openEpisode(id: String, play: Boolean = false) = request {
                val episode = active.phone.episode(id)
                val open = EpisodePage(episode)
                pages.add(Page(episode.title, episode = open))
                if (play) { open.loadChapters(active); listen(open, null) }
            }
            fun openSaid(hit: TranscriptHit) = request {
                chosen()
                val episode = active.phone.episode(hit.episodeId)
                val under = EpisodePage(episode)
                pages.add(Page(episode.title, episode = under))
                // Not shown yet, so it doesn't load them itself.
                scope.launch { under.loadChapters(active) }
                pages.add(Page("Transcript", transcript = TranscriptPage(under, hit.transcriptId, hit.passage)))
            }
            // The remote starts on the first thing in it, or on Play.
            fun openPlaylist(id: String) = request {
                val playlist = active.phone.playlist(id)
                pages.add(Page(playlist.name, playlist = PlaylistPage(playlist)).apply { left = playlist.items?.firstOrNull()?.takeIf { it.track == null && it.video == null }?.id })
            }
            fun openCollection(id: String) = request {
                val collection = active.phone.collection(id)
                pages.add(Page(collection.name, collection = CollectionPage(collection)).apply { left = collection.books?.firstOrNull()?.id })
            }
            fun openSeries(id: String) = request {
                val series = active.phone.series(id)
                pages.add(Page(series.name, series = SeriesPage(series)).apply { left = series.books?.firstOrNull()?.id })
            }
            fun openAuthor(id: String, library: String?) = request {
                val author = active.phone.author(id, library)
                pages.add(Page(author.name, author = AuthorPage(author, library)).apply { left = author.series?.firstOrNull()?.id ?: author.books?.firstOrNull()?.id })
            }
            fun open(video: Video) {
                chosen()
                page.opened = video.id
                video.impression?.let { shown -> scope.launch {
                    try { active.phone.opened(shown) }
                    catch (e: CancellationException) { throw e }
                    catch (_: Exception) { /* Only a count is lost. */ }
                } }
                if (video.kind == "audiobook") return openBook(video.id)
                request {
                    val detail = active.phone.detail(video.id)
                    pages.add(Page(detail.title, detail = detail))
                }
            }
            fun openPerson(id: String) = request {
                chosen()
                val person = active.phone.person(id)
                pages.add(Page(person.name, person = PersonPage(person)).apply { left = person.shelves.first().second.first().id })
            }
            fun openFilms(collection: Long) = request {
                val films = active.phone.films(collection)
                pages.add(Page(films.name, films = FilmsPage(films)).apply { left = films.items?.firstOrNull()?.id })
            }
            val taken = remote?.takeIf { it.tv != null }
            fun watch(video: Video, from: List<Video> = emptyList()) {
                if (taken != null) taken.watch(video, page.playlist?.playlist?.id?.takeIf { from.isNotEmpty() }, page.edition)
                else if (job == null) start(video, from, video.edition(page.edition, active.keep, active.offline)?.fileId)
            }
            fun watch(channel: Channel) { chosen(); if (taken != null) taken.tune(channel) else if (job == null) start(channel) }
            fun openTvs() { pages.add(Page("TV", tvs = true)) }
            fun listen(station: Station) = chosen().also { listening.tune(active, address, viewer, station) }
            fun songs() = listening.songs(active, address, viewer).also { chosen() }
            fun openAlbum(id: String) = request { chosen(); active.phone.album(id).let { pages.add(Page(it.title, album = it)) } }
            fun openKept(item: Kept) {
                if (item.album) openAlbum(item.id) else if (item.episode) openEpisode(item.id) else if (!item.video) openBook(item.id) else request {
                    val detail = active.phone.detail(item.id).keptAs(item)
                    pages.add(Page(detail.title, detail = detail))
                }
            }
            fun openArtist(id: String) = request { chosen(); active.phone.artist(id).let { pages.add(Page(it.name, artist = it)) } }
            val acts = likes?.let { MusicActs(active, page, it, listening.music, { songs, index, shuffle -> if (songs.isNotEmpty()) songs().play(songs, index, shuffle) },
                { songs, next -> songs().add(songs, next) }, ::openAlbum, ::openArtist,
                { library, genre -> pages.add(Page(genre, music = MusicLibrary(active.phone, library, MusicFilter(genre = genre)))) },
                { page.left = "lyrics"; pages.add(Page("Lyrics", lyrics = LyricsPage())) }, active.keep, listening::remove, listening::evenOut) { change -> request { change() } } }
            fun openBoost(to: Payee) { pages.add(Page("Boost", boost = BoostPage(to))) }
            fun openWish(wish: Wish) { pages.add(Page(wish.title.title, wish = wish)) }
            fun openLibrary(lib: Library) { pages.add(when (lib.kind) {
                "audiobooks" -> Page(lib.name, books = BookLibrary(lib.id))
                "podcasts" -> Page(lib.name, shows = ShowLibrary(lib.id, settings))
                "music" -> Page(lib.name, music = MusicLibrary(active.phone, lib.id))
                "livetv" -> Page(lib.name, live = LivePage(lib.id))
                "radio" -> Page(lib.name, radio = RadioPage(lib.id))
                else -> Page(lib.name, library = active.titles(lib.id))
            }) }
            fun openRequests() { if (page.browse != null) page.left = "requests"; pages.add(Page("Requests", requests = true)) }
            val columns = coverColumns(LocalConfiguration.current.screenWidthDp.dp - if (isTv) 88.dp else side * 2)
            val loading = page.library?.let { loadAhead(it, Triple(it.filter, it.videos.size, it.view), { it.done || it.view != TitleView.All }, page.scroll, it::more) }
                ?: page.music?.let { loadAhead(it, it.filter to it.pages, it::done, page.scroll, it::more) }
            val reading = page.transcript?.let { open -> listening.player?.takeIf { it.book.id == open.open.episode.id } }
            Column(Modifier.padding(horizontal = side)) {
                page.transcript?.let { open -> key(page) { TranscriptHead(active, open, page.scroll, reading, !busy) { from -> listen(open.open, from) } } }
                page.lyrics?.let { open -> listening.music?.let { LyricsHead(active, open, page.scroll, it) } }
            }
            val libraries = pages.first().browse.opened
            val tiles = @Composable { LibraryTiles(libraries, !busy, { page.left = it.id; openLibrary(it) },
                { Modifier.remoteFocus(page.left == it.id || page.left == null && it == libraries.first()) }) { path, modifier ->
                artwork(active, path)?.let { Image(it, null, modifier, contentScale = ContentScale.Crop) }
            } }
            fun openDiscover() { asking?.forgetPicks(); page.left = "discover"; pages.add(Page("Discover", discover = true)) }
            val places = @Composable { Places(!busy, ::openDiscover, ::openRequests) }
            Dragged(page.scroll)
            Pulled({ request { pages.first().browse = active.read("home"); personal?.load(); asking?.news() } }.takeIf { !isTv && page.browse != null }, busy) { key(page) { LazyColumn(state = page.scroll, verticalArrangement = Arrangement.spacedBy(PAGE_GAP), contentPadding = PaddingValues(side, 0.dp, side, 32.dp)) {
                if (page.detail == null && page.heard == null && page.show == null && page.playlist == null && page.collection == null && page.series == null && page.author == null && page.wish == null && page.programme == null && page.transcript == null && page.album == null && page.artist == null && page.person == null && page.films == null && !page.nowPlaying && page.lyrics == null && page.boost == null && !page.tvs && (isTv || page.browse == null)) item { Heading(page.title) }
                page.browse?.let { data ->
                    if (!isTv) item(key = "head") { HomeHead(personal?.viewer, !busy, remote, ::openTvs) { show(Tab.SETTINGS) } }
                    if (isTv) item(key = "search") { SideButton({ page.left = "search"; pages.add(Page("Search", finder = active.finder())) },
                        Modifier.fillMaxWidth().remoteFocus(page.left == "search" || page.left == null && libraries.isEmpty())) { Text("Search") } }
                    // Next to wide buttons: from the library tiles, the remote would pass it by.
                    asking?.let { news(it, ::openRequests) { change -> request { change() } } }
                    // A TV has no other way to them, so its own come first whatever the profile chose.
                    if (isTv) {
                        item(key = "asking") { Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                            SideButton(::openDiscover, Modifier.weight(1f).remoteFocus(page.left == "discover")) { Text("Discover") }
                            SideButton(::openRequests, Modifier.weight(1f).remoteFocus(page.left == "requests")) { Text("Requests") }
                        } }
                        if (libraries.isNotEmpty()) item(key = "libraries") { tiles() }
                    } else if (libraries.isEmpty() || "libraries" !in personal.rails) item(key = "places") { places() }
                    val heard = shelves?.takeIf { libraries.any { it.kind == "audiobooks" } }
                    personal.rails.forEach { rail -> when (rail) {
                        "libraries" -> if (!isTv && libraries.isNotEmpty()) item(key = rail) { tiles(); Spacer(Modifier.height(8.dp)); places() }
                        "continue_watching" -> if (!isTv) wideShelf(active, page, RAIL_LABELS.getValue(rail), data.continueWatching, ::open, rail) else shelf(active, page, RAIL_LABELS.getValue(rail), data.continueWatching, ::open, rail)
                        "next_up" -> shelf(active, page, RAIL_LABELS.getValue(rail), data.nextUp, ::open, rail)
                        "on_now" -> tileShelf(page, RAIL_LABELS.getValue(rail), onNow, Channel::id, ::watch, rail, width = 180.dp, whole = { show(Tab.LIVE) }.takeUnless { isTv }) { channel, modifier, click ->
                            ShelfCard(modifier, click) { OnNowTile(channel) { Logo(active, channel.logoUrl, channel.name, it, Color.Transparent) } }
                        }
                        "recently_added" -> shelf(active, page, RAIL_LABELS.getValue(rail), data.recentlyAdded, ::open, rail)
                        "latest" -> data.latest.orEmpty().forEach { row ->
                            // A TV has the libraries' tiles above.
                            val whole = libraries.find { it.id == row.libraryId }.takeUnless { isTv }?.let { { openLibrary(it) } }
                            shelf(active, page, "Latest in ${row.libraryName}", row.items, ::open, "latest-${row.libraryId}", whole)
                        }
                        "recommendations" -> personal?.let { own ->
                            genrePicks(own) { change -> request { change() } }
                            own.rows.forEachIndexed { i, row -> shelf(active, page, row.title, row.items, ::open, "recommended-$i") }
                        }
                        else -> heard?.let { bookShelves(active, page, it, listOf(rail), { book -> openBook(book.id) }, ::openSeries, { author -> openAuthor(author, null) }) { change -> request { change(); shelves = active.phone.shelves() } } }
                    } }
                    if (libraries.isEmpty() && listOf(data.continueWatching, data.nextUp, data.recentlyAdded, personal?.rows).all { it.isNullOrEmpty() }) item { Text("No titles found.") }
                }
                page.library?.let { library(active, page, it, columns, loading!!, ::openFilms, { lists(active, page, it.lists, ::openPlaylist, ::openCollection) { change -> request { change() } } }, ::open) }
                page.person?.let { person(active, page, it, columns, ::open) }
                page.films?.let { films(active, page, it, columns, ::open) }
                page.books?.let { bookLibrary(active, page, it, personal.rails, columns, { book -> openBook(book.id) }, ::openSeries, { author -> openAuthor(author, it.id) }, {
                    lists(active, page, it.lists, ::openPlaylist, ::openCollection, manage) { change -> request { change() } }
                }) { change -> request { change() } } }
                page.book?.let { open -> book(active, page, open, listening, !busy, ::openSeries, { openAuthor(it, open.book.libraryId) }, { from -> listening.play(active, address, viewer, open.book, from) }, manage) { change -> request { change() } } }
                page.shows?.let { showLibrary(active, page, it, columns, { show -> openShow(show.id) }) {
                    lists(active, page, it.lists, ::openPlaylist, ::openCollection) { change -> request { change() } }
                } }
                // The tile that led here is gone, so the remote starts afresh.
                page.playlist?.let { playlist(active, page, it, ::openBook, ::openEpisode, ::open, ::watch, acts, { pages.remove(page); pages.last().left = null }) { change -> request { change() } } }
                page.collection?.let { collection(active, page, it, columns, manage, { pages.remove(page) }) { book -> openBook(book.id) } }
                page.show?.let { show(active, page, it, !busy, { episode -> openEpisode(episode.id) }, { episode -> openEpisode(episode.id, play = true) }, boosts?.let { ::openBoost }) { change -> request { change() } } }
                page.episode?.let { open -> episode(active, page, open, listening, !busy, ::openShow,
                    { pages.add(Page("Transcript", transcript = TranscriptPage(open))) }, { from -> listen(open, from) }, boosts?.let { ::openBoost }) { change -> request { change() } } }
                page.boost?.let { open -> boosts?.let { boost(it, open) { pages.add(Page("What you've sent", payments = PaymentsPage())) } } }
                page.payments?.let { payments(active.phone, it, !busy) { change -> request { change() } } }
                page.transcript?.let { open -> transcript(open, reading, !busy) { from -> listen(open.open, from) } }
                page.series?.let { series(active, page, it, columns, { book -> openBook(book.id) }) { author -> openAuthor(author, it.series.libraryId) } }
                page.author?.let { author(active, page, it, columns, { book -> openBook(book.id) }, ::openSeries) }
                page.listened?.let { heard(active, page, it, ::openBook, ::openEpisode, ::openShow) { change -> request { change() } } }
                page.finder?.let { search(active, page, it, columns, { show -> openShow(show.id) }, ::openSaid, ::openPerson, ::watch, ::listen, acts, recent, { change -> request { change() } }, ::open)
                    // A profile can leave them off Home.
                    if (!isTv && it.query.isEmpty() && libraries.isNotEmpty()) item(key = "libraries") { tiles() }
                }
                if (acts != null) {
                    page.music?.let { musicLibrary(it, acts, columns, loading!!, !busy) {
                        lists(active, page, it.lists, ::openPlaylist, ::openCollection) { change -> request { change() } }
                    } }
                    page.album?.let { album(it, acts, !busy) }
                    page.artist?.let { artist(it, acts, columns, !busy) }
                    if (page.nowPlaying) listening.music?.let { nowPlaying(it, acts) }
                    page.lyrics?.let { open -> listening.music?.let { lyrics(open, it) } }
                }
                page.live?.let { live(active, page, it, scope, ::watch) { channel, programme -> pages.add(Page(programme.title, programme = ProgrammePage(channel, programme))) } }
                page.programme?.let { programme(active, it, ::watch) }
                page.radio?.let { radio(active, page, it, listening.radio, ::listen) { change -> request { change() } } }
                page.detail?.let { video -> detail(active, page, video, above, personal?.feedback?.get(video.id), !busy, { watch(it) }, ::open, ::openPerson, ::openFilms,
                    { played, favorite -> request { page.detail = video.copy(userState = active.phone.mark(video.id, played, favorite)); personal?.changed() } }, listening::remove,
                    { signal -> request { personal?.rate(video.id, signal) } }, remote, ::openTvs) }
                if (page.tvs) remote?.let { televisions(it, personal?.viewer?.name.orEmpty(), { chosen -> if (chosen.playing == null) pages.remove(page) }) { path, modifier -> Shown(active, path, modifier) } }
                asking?.let { asking ->
                    if (page.discover) discover(active, page, asking, ::openWish)
                    // The web's page needs a touch screen, as the admin ones do.
                    if (page.requests) requests(page, asking, manage?.let { { it("/requests") } }, ::openWish) { change -> request { change() } }
                    page.wish?.let { wish(active, it, asking, ::openRequests) { change -> request { change() } } }
                }
                if (page.downloads) listening.keep?.let { downloads(it, active.offline, !busy, ::openKept, listening::remove) }
                if (page.preferences || page.preference != null) personal?.let { preferences(page, it, page.preference) { change -> request { change() } } }
                if (page.tab == Tab.SETTINGS) personal?.let { own -> settings(own.viewer, active.base, !busy, { pages.add(Page(it.label, preference = it)) },
                    listOfNotNull(SettingsRow("Requests", Icons.inbox, ::openRequests),
                        SettingsRow("Your listening", Icons.chart) { pages.add(Page("Your listening", listened = HeardPage())) }
                            .takeIf { pages.first().browse?.libraries.orEmpty().any { it.kind == "audiobooks" || it.kind == "podcasts" } }),
                    manage?.let { { page -> it("/$page") } },
                    listOf(SettingsRow("Switch profile", Icons.people, ::switchProfile),
                        SettingsRow("Change server", Icons.swap) { while (pages.size > 1) pages.removeAt(pages.lastIndex); back() })) }
                if (isTv && page.browse?.libraries.orEmpty().any { it.kind == "audiobooks" || it.kind == "podcasts" }) item {
                    SideButton({ page.left = "listened"; pages.add(Page("Your listening", listened = HeardPage())) },
                        Modifier.fillMaxWidth().remoteFocus(page.left == "listened")) { Text("Your listening") }
                }
                if (isTv && page.browse != null) item {
                    SideButton({ page.left = "preferences"; pages.add(Page("Preferences", preferences = true)) },
                        Modifier.fillMaxWidth().remoteFocus(page.left == "preferences")) { Text("Preferences") }
                }
            } }
            if (!isTv) page.library?.takeIf { it.lettered }?.let { LetterIndex(it, Modifier.align(Alignment.CenterEnd)) }
            }
        } }
        Column(Modifier.padding(horizontal = side)) {
        remote?.takeIf { page?.tvs != true || profiles != null }?.let { far ->
            TvBar(far, { pages.add(Page("TV", tvs = true)); Unit }.takeIf { page != null && profiles == null }) { path, modifier -> Shown(api!!, path, modifier) }
        }
        listening.radio?.let { MiniRadio(listening.api!!, it, listening::close) }
        listening.music?.takeIf { page?.nowPlaying != true || profiles != null }?.let { music ->
            fun open() {
                // From its lyrics, go back to it.
                if (page?.lyrics != null) { pages.removeAt(pages.lastIndex); return }
                // Back starts the remote on the page's first button again.
                if (page?.left == STARTED) page.left = null
                pages.add(Page("Now playing", nowPlaying = true))
            }
            MiniMusic(listening.api!!, music, ::open.takeIf { page != null && profiles == null }, listening::close)
        }
        // Its own page has the full controls.
        listening.player?.takeIf { it.book.id != page?.heard || profiles != null }?.let { playing ->
            fun open() {
                // From its transcript, go back to it.
                if (page?.transcript?.open?.episode?.id == playing.book.id) pages.removeAt(pages.lastIndex)
                else if (job == null) request {
                    val phone = api!!.phone
                    pages.add(if (playing.episode == null) phone.book(playing.book.id).let { Page(it.title, book = BookPage(it)) }
                        else phone.episode(playing.book.id).let { Page(it.title, episode = EpisodePage(it)) })
                }
            }
            MiniPlayer(listening.api!!, playing, ::open.takeIf { page != null && profiles == null }, listening::close)
        }
        // Out of the keyboard's way.
        if (!isTv && page != null && profiles == null && api?.offline != true && WindowInsets.ime.getBottom(LocalDensity.current) == 0)
            TabBar(tabs(pages.first().browse?.libraries.orEmpty()), pages.getOrNull(1)?.tab ?: Tab.HOME, !busy, ::show)
        }
    } } }
}

/** What a TV shows, whole: a poster, a cover or a logo. */
@Composable private fun Shown(api: Connection, path: String, modifier: Modifier) { artwork(api, path)?.let { Image(it, null, modifier, contentScale = ContentScale.Fit) } }

@Composable private fun Heading(text: String) = Text(text, style = MaterialTheme.typography.headlineSmall)
