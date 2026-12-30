import androidx.compose.foundation.Image
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.ui.Alignment
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.ComposeUIViewController
import kotlinx.coroutines.*
import parlour.api.Book
import parlour.api.Browse
import parlour.api.Channel
import parlour.api.Episode
import parlour.api.Library
import parlour.api.Shelves
import parlour.api.Station
import parlour.api.TranscriptHit
import parlour.api.Viewer
import parlour.api.Video
import parlour.api.Plan
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlin.coroutines.resume
import kotlinx.cinterop.addressOf
import kotlinx.cinterop.convert
import kotlinx.cinterop.usePinned
import platform.AVFoundation.AVPlayer
import platform.AVFoundation.eligibleForHDRPlayback
import platform.CoreMedia.kCMVideoCodecType_HEVC
import platform.Foundation.NSDate
import platform.Foundation.timeIntervalSince1970
import platform.Security.SecRandomCopyBytes
import platform.Security.errSecSuccess
import platform.Security.kSecRandomDefault
import platform.UIKit.UIDevice
import platform.UIKit.UIUserInterfaceIdiomPad
import platform.VideoToolbox.VTIsHardwareDecodeSupported

interface Transport {
    fun send(origin: String, path: String, method: String, body: String?, by: Signed?, done: (String?, String?) -> Unit)
    fun entries(): List<String>
    fun load(address: String): String?
    fun store(address: String, record: String?): Boolean
    fun play(origin: String, plan: Plan, viewing: Viewing)
    /** Opens the live TV screen. */
    fun watch(live: LiveTv)
    /** Plays audiobooks, music and radio, also while the phone is locked. */
    fun speaker(): Speaker
    fun files(): KeptFiles
    /** Opens a page of the web UI over the app, for admins (D120). [closed]: it was left. */
    fun admin(origin: String, page: String, closed: () -> Unit)
    /** Loads a picture from outside the server, without the sign-in. */
    fun picture(address: String, done: (String?) -> Unit)
    /** Closes the open player, which then reports its stop. */
    fun close()
    /** Gets an https address, without the sign-in. */
    fun fetch(address: String, done: (String?) -> Unit)
    /** Opens a wss address. */
    fun line(address: String, done: (Line?) -> Unit)
    /** This phone's secure storage for wallets, apart from the sign-ins. */
    fun secret(name: String): String?
    fun keepSecret(name: String, text: String?): Boolean
    fun forgetSecrets(prefix: String)
}

/** An open connection to a wallet's relay. */
interface Line {
    fun send(text: String, done: (Boolean) -> Unit)
    fun next(done: (String?) -> Unit)
    fun close()
}

private suspend fun <T : Any> asked(ask: ((T?) -> Unit) -> Unit): T = suspendCancellableCoroutine { waiting ->
    ask { answer -> if (waiting.isActive) waiting.resumeWith(answer?.let { Result.success(it) } ?: Result.failure(Unreachable())) }
}

private class PhonePurse(private val transport: Transport) : Purse {
    override suspend fun relay(address: String): Relay {
        val line = asked<Line> { transport.line(address, it) }
        return object : Relay {
            override suspend fun send(text: String) { asked<Unit> { done -> line.send(text) { done(if (it) Unit else null) } } }
            override suspend fun next() = asked<String> { line.next(it) }
            override fun close() = line.close()
        }
    }
    override suspend fun fetch(address: String) = asked<String> { transport.fetch(address, it) }
    @OptIn(kotlinx.cinterop.ExperimentalForeignApi::class)
    override fun random(size: Int) = ByteArray(size).also { bytes ->
        check(bytes.usePinned { SecRandomCopyBytes(kSecRandomDefault, size.convert(), it.addressOf(0)) } == errSecSuccess)
    }
    override fun now() = NSDate().timeIntervalSince1970.toLong()
    override fun load(name: String) = transport.secret(name)
    override fun store(name: String, text: String?) = transport.keepSecret(name, text)
    override fun forget(prefix: String) = transport.forgetSecrets(prefix)
}

/** The web UI's pages for admins (D120). What they can change is loaded again
 *  after each visit. */
internal class WebAdmin(private val show: (String, () -> Unit) -> Unit) {
    var visits by mutableStateOf(0)
        private set
    fun open(page: String) = show(page) { visits++ }
}

/** What the open player tells the app, and asks of it. A null plan means
 *  the change failed. [again]: the stream broke off. */
interface Viewing {
    fun report(position: Long, stopped: Boolean, failed: Boolean)
    fun audio(streamIndex: Int, position: Long, done: (Plan?) -> Unit)
    fun again(position: Long, done: (Plan?) -> Unit)
    fun next(position: Long, done: (Plan?) -> Unit)
}

private suspend fun Transport.call(origin: String, path: String, method: String = "GET", body: String? = null, by: Signed? = null) =
    suspendCancellableCoroutine<String> { continuation ->
        send(origin, path, method, body, by) { data, message ->
            if (continuation.isActive) {
                if (data != null) continuation.resume(data)
                else if (message == STOPPED_BY_ADMIN) continuation.resumeWith(Result.failure(StoppedByAdmin()))
                else if (message == NOT_READY) continuation.resumeWith(Result.failure(NotReady()))
                else if (message == UNREACHABLE) continuation.resumeWith(Result.failure(Unreachable()))
                else if (message == GONE) continuation.resumeWith(Result.failure(Gone()))
                else if (message == OTHER_PROFILE) continuation.resumeWith(Result.failure(OtherProfile()))
                else continuation.resumeWith(Result.failure(TransportError(message.orEmpty())))
            }
        }
    }

private suspend fun Transport.picture(address: String) = suspendCancellableCoroutine<String> { continuation ->
    picture(address) { data -> if (continuation.isActive) continuation.resumeWith(data?.let { Result.success(it) } ?: Result.failure(TransportError("No picture."))) }
}

@OptIn(kotlinx.cinterop.ExperimentalForeignApi::class)
private val hevcChip get() = VTIsHardwareDecodeSupported(kCMVideoCodecType_HEVC)

/** What this device plays: from [files], for downloads, or only streams.
 *  HEVC isn't under `direct`: iOS refuses a file that tags it `hev1`, and the server's copy says `hvc1`. */
private fun plays(files: Boolean): String {
    val hevc = hevcChip
    val direct = if (files) """{"container":"mp4","video":["h264"],"audio":["aac","ac3","eac3","alac","mp3"]}""" else ""
    return """{"caps":{"hardware_hevc":$hevc,"direct":[$direct],
        "hls":{"video":["h264"${if (hevc) ",\"hevc\"" else ""}],"audio":["aac","ac3","eac3"]},
        "ten_bit":[${if (hevc) "\"hevc\"" else ""}],"hdr":[${if (hevc && AVPlayer.eligibleForHDRPlayback) "\"hdr10\",\"hlg\"" else ""}]}}"""
}

/** One screen on the back stack. It keeps its own scroll position. */
private class Page(val title: String, detail: Video? = null,
                   val library: LibraryTitles? = null, val finder: Finder? = null, val person: PersonPage? = null, val films: FilmsPage? = null,
                   val books: BookLibrary? = null, val book: BookPage? = null,
                   val shows: ShowLibrary? = null, val show: ShowPage? = null, val episode: EpisodePage? = null, val transcript: TranscriptPage? = null,
                   val playlist: PlaylistPage? = null, val collection: CollectionPage? = null,
                   val series: SeriesPage? = null, val author: AuthorPage? = null, val listening: ListeningPage? = null, val preference: Preference? = null, val tab: Tab? = null,
                   val discover: Boolean = false, val requests: Boolean = false, val wish: Wish? = null,
                   val live: LivePage? = null, val programme: ProgrammePage? = null, val radio: RadioPage? = null, val downloads: Boolean = false,
                   val music: MusicLibrary? = null, val album: AlbumPage? = null, val artist: ArtistPage? = null, val nowPlaying: Boolean = false, val lyrics: LyricsPage? = null,
                   val boost: BoostPage? = null, val payments: PaymentsPage? = null, val tvs: Boolean = false) {
    var detail by mutableStateOf(detail)
    /** The edition chosen here (D158), by its file. */
    var edition by mutableStateOf<String?>(null)
    var related by mutableStateOf<List<Video>?>(null)
    /** The episode a show's Play button opens. */
    var next by mutableStateOf<Video?>(null)
    /** The title last opened from here, and the [Personal.changes] this page shows. */
    var opened: String? = null
    var shown: Int? = null

    /** The book or episode this page is about. */
    val heard get() = book?.book?.id ?: episode?.episode?.id

    val scroll = LazyListState()
}

fun phoneController(transport: Transport) = ComposeUIViewController {
    val scope = rememberCoroutineScope()
    var origin by remember { mutableStateOf("") }
    var name by remember { mutableStateOf("") }
    var password by remember { mutableStateOf("") }
    var pin by remember { mutableStateOf("") }
    var profiles by remember { mutableStateOf<List<Viewer>?>(null) }
    var selected by remember { mutableStateOf<Viewer?>(null) }
    var home by remember { mutableStateOf<Browse?>(null) }
    var signed by remember { mutableStateOf(false) }
    var busy by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf("") }
    var entries by remember { mutableStateOf(transport.entries()) }
    var restored by remember { mutableStateOf(false) }
    var phone by remember { mutableStateOf<Phone?>(null) }
    val webAdmin = remember { WebAdmin { page, closed -> transport.admin(origin, page, closed) } }
    val pages = remember { mutableStateListOf<Page>() }
    val homeScroll = rememberLazyListState()
    val profileScroll = rememberLazyListState()
    var shelves by remember { mutableStateOf<Shelves?>(null) }
    var player by remember { mutableStateOf<BookPlayer?>(null) }
    var radio by remember { mutableStateOf<RadioPlayer?>(null) }
    var music by remember { mutableStateOf<MusicPlayer?>(null) }
    var likes by remember { mutableStateOf<Likes?>(null) }
    var recent by remember { mutableStateOf<RecentSearches?>(null) }
    var personal by remember { mutableStateOf<Personal?>(null) }
    var asking by remember { mutableStateOf<Asking?>(null) }
    /** The TV this phone is the remote of (D190). */
    var remote by remember { mutableStateOf<Remote?>(null) }
    val purse = remember { PhonePurse(transport) }
    var boosts by remember { mutableStateOf<Boosts?>(null) }
    var keep by remember { mutableStateOf<Keep?>(null) }
    /** The server says the sign-in is on another profile than the one on screen. */
    var strayed by remember { mutableStateOf(false) }
    /** Opened from the sign-in screen without the server: nothing is sent. */
    var offline by remember { mutableStateOf(false) }
    /** The saved sign-in in use, by the address it is kept under. */
    var saved by remember { mutableStateOf("") }
    var owners by remember { mutableStateOf(transport.files().owners()) }
    var locked by remember { mutableStateOf<Owner?>(null) }
    // Chapters can arrive after playing started.
    val heard = pages.lastOrNull { it.episode != null && it.heard == player?.book?.id }?.episode
    LaunchedEffect(player, heard?.chapters) { player?.learned(heard?.chapters.orEmpty()) }
    // Home again after something that changes its rows, once it is back in view.
    LaunchedEffect(personal, personal?.stale, pages.isEmpty()) {
        val own = personal ?: return@LaunchedEffect
        if (pages.isEmpty() && own.stale) try { home = phone!!.home(); own.load() }
        catch (e: CancellationException) { throw e }
        catch (_: Exception) { /* The rows from before still stand; pulling them down tries again. */ }
    }
    // Home's book shelves, again each time it comes back into view.
    LaunchedEffect(home, pages.isEmpty()) {
        if (pages.isEmpty() && home?.libraries.orEmpty().any { it.kind == "audiobooks" }) try { shelves = phone?.shelves() }
        catch (e: CancellationException) { throw e }
        catch (_: Exception) { /* The rest of Home still shows. */ }
    }
    val onNow = rememberOnNow(phone, personal?.viewer?.id, personal?.changes, home, pages.isEmpty() && !offline)
    Returning { personal?.changed() }
    // Requests that arrived, each time Home comes back into view.
    LaunchedEffect(asking, pages.isEmpty()) {
        if (pages.isEmpty()) try { asking?.news() }
        catch (e: CancellationException) { throw e }
        catch (_: Exception) { /* Only the notice is missing. */ }
    }
    LaunchedEffect(pages.lastOrNull()) {
        val page = pages.lastOrNull() ?: return@LaunchedEffect
        page.detail?.let { if (page.related == null && !offline) { page.next = upNext(phone!!, it); page.related = related(phone!!, it) } }
    }
    Following(remote, pages.lastOrNull()?.tvs == true)
    // What was watched on the TV, on the pages of this phone.
    LaunchedEffect(remote?.changes) {
        if ((remote?.changes ?: 0) == 0) return@LaunchedEffect
        personal?.changed()
        val page = pages.lastOrNull() ?: return@LaunchedEffect
        try { page.detail?.let { page.detail = phone!!.detail(it.id) } }
        catch (e: CancellationException) { throw e }
        catch (_: Exception) { /* What it showed before still stands. */ }
    }
    // Watched ticks and counts, once a page is back in view after something changed them.
    LaunchedEffect(pages.lastOrNull(), personal?.changes) {
        val page = pages.lastOrNull() ?: return@LaunchedEffect
        val now = personal?.changes ?: return@LaunchedEffect
        if (page.shown != null && page.shown != now) try {
            page.detail?.takeIf { it.withOthers }?.let { page.detail = phone!!.detail(it.id); page.next = upNext(phone!!, it) }
            page.library?.let { titles -> page.opened?.let { titles.learned(phone!!.detail(it)) } }
            page.playlist?.run { playlist = phone!!.playlist(playlist.id) }
        } catch (e: CancellationException) { throw e }
        catch (_: Exception) { return@LaunchedEffect /* Tried again next time. */ }
        page.shown = now
    }
    fun closePlayer() {
        // The pages outlive the player, and resume from where it was.
        player?.let { closing ->
            pages.forEach { page ->
                page.book?.takeIf { it.book.id == closing.book.id }?.let { it.book = it.book.copy(progress = closing.left) }
                page.episode?.takeIf { it.episode.id == closing.book.id }?.let { it.episode = it.episode.copy(progress = closing.left) }
            }
            closing.close()
        }
        player = null; radio?.close(); radio = null
        music?.close(); music = null
        pages.removeAll { it.nowPlaying || it.lyrics != null }
    }
    fun connect(address: String) = Phone { method, path, body, by ->
        val send: suspend () -> String = { transport.call(address, path, method, body, by) }
        try { keep?.takeIf { it.owner.viewer == by?.profile }?.answer(method, path, send) ?: send() }
        catch (e: OtherProfile) { if (by?.profile == personal?.viewer?.id) strayed = true; throw e }
    }
    // The answer to a choice never came, though the server took it, or the profile was removed.
    LaunchedEffect(strayed, busy) {
        if (strayed && !busy) try { profiles = phone?.profiles(); selected = null; error = OtherProfile().message!! }
        catch (e: CancellationException) { throw e }
        catch (_: Exception) { /* The next request finds out again. */ }
        finally { strayed = false }
    }
    fun removeDownload(id: String) {
        if (player?.book?.id == id && player?.local == true || music?.playsFrom(id) == true) closePlayer()
        keep?.remove(id)
    }
    fun openKeep(api: Phone, viewer: Viewer) {
        val server = api.server ?: return
        keep = Keep(api, transport.files(), Owner(server, viewer.id, viewer.name, viewer.hasPin, saved), origin, scope, plays = { plays(files = true) })
    }
    // Sends what was heard without the server once it is back, and looks for newer versions once.
    LaunchedEffect(keep) {
        val own = keep?.takeUnless { offline } ?: return@LaunchedEffect
        var checked = false
        while (true) {
            try { own.push(); if (!checked) { own.check(); checked = true } }
            catch (e: CancellationException) { throw e }
            catch (_: Exception) { /* Kept, and tried again. */ }
            delay(30_000)
        }
    }
    fun run(block: suspend () -> Unit) {
        if (busy) return
        busy = true
        error = ""
        scope.launch {
            try { block() }
            catch (e: CancellationException) { throw e }
            catch (e: TransportError) { error = e.message.orEmpty() }
            catch (_: Exception) { error = "Unexpected reply. Check the Parlour server version." }
            finally { busy = false }
        }
    }
    /** Leaves nothing of the profile on screen, or to send from. */
    fun leave() {
        pages.clear(); shelves = null; home = null; personal = null; likes = null; recent = null; asking = null; boosts = null; remote = null
        signed = false; strayed = false; keep?.close(); keep = null
    }
    /** Opens [viewer]'s Home: after signing in, or from another profile. */
    suspend fun enter(viewer: Viewer) {
        val api = phone!!
        val entered = pin
        val other = viewer.id != personal?.viewer?.id
        if (other) closePlayer()
        if (restored) {
            api.select(viewer, entered)
            if (viewer.hasPin) transport.load(saved)?.let { transport.store(saved, it.withPin(viewer.id, entered)) }
        } else {
            api.signIn(name, password, viewer, entered)
            // Signing in once more would add a device, so trying again only selects.
            restored = true; password = ""; saved = origin
            try {
                if (!transport.store(origin, api.save().withPin(viewer.id, entered))) error = "Could not save sign-in."
                entries = transport.entries()
            } catch (e: CancellationException) { throw e }
            catch (_: Exception) { error = "Signed in for this session only." }
        }
        if (other) {
            // Before anything else can fail: the server is on this one now.
            leave()
            val own = api.of(viewer.id)
            phone = own
            val entering = own.viewer()
            val first = own.home()
            homeScroll.requestScrollToItem(0)
            openKeep(own, entering)
            home = first
            personal = Personal(own, entering)
            likes = Likes(own)
            recent = RecentSearches(own)
            asking = Asking(own)
            remote = Remote(own, scope)
            boosts = own.server?.let { Boosts.of(own, purse, it, viewer.id) }?.also { it.startSettling() }
            signed = true
        }
        profiles = null; selected = null; pin = ""
    }
    suspend fun choose(viewers: List<Viewer>) {
        require(viewers.isNotEmpty())
        val only = viewers.automaticViewer()
        if (only == null) profiles = viewers else enter(only)
    }
    /** Something a search found is being opened: that search is worth keeping. */
    fun chosen() {
        val query = pages.lastOrNull()?.finder?.answered ?: return
        scope.launch {
            try { recent?.add(query) }
            catch (e: CancellationException) { throw e }
            catch (_: Exception) { /* Only a shortcut is lost. */ }
        }
    }
    fun openBook(id: String) {
        if (pages.lastOrNull()?.heard == id) return
        run {
            val book = phone!!.book(id)
            pages.add(Page(book.title, book = BookPage(book)))
        }
    }
    fun openShow(id: String) {
        chosen()
        if (pages.lastOrNull()?.show?.show?.id == id) return
        run {
            val show = phone!!.show(id)
            pages.add(Page(show.title, show = ShowPage(show)))
        }
    }
    /** [from] null: where it was left. */
    fun listen(book: Book, from: Long?, episode: Episode? = null) {
        if (player?.book?.id != book.id) {
            closePlayer()
            // Speed is kept per book, and per show.
            player = BookPlayer(phone!!, keep?.local(book, episode) ?: book, origin, transport.speaker(), scope, savedSpeed(episode?.podcastId ?: book.id), episode, keep = keep,
                heard = boosts?.let { { heard, ms -> heard.payee?.let { to -> it.heard(to, ms) } } })
        }
        from?.let { player?.seek(it) }
        player?.play()
    }
    /** [play]: starts it too, as Play in a show's list does. */
    fun openEpisode(id: String, play: Boolean = false) {
        // From its transcript, go back to it.
        if (pages.lastOrNull()?.transcript?.open?.episode?.id == id) { pages.removeAt(pages.lastIndex); return }
        if (pages.lastOrNull()?.heard == id) return
        run {
            val episode = phone!!.episode(id)
            val open = EpisodePage(episode)
            pages.add(Page(episode.title, episode = open))
            if (play) { open.loadChapters(phone!!); listen(episode.asBook(open.chapters.orEmpty()), null, episode) }
        }
    }
    fun openSaid(hit: TranscriptHit) = run {
        chosen()
        val episode = phone!!.episode(hit.episodeId)
        val under = EpisodePage(episode)
        pages.add(Page(episode.title, episode = under))
        // Not shown yet, so it doesn't load them itself.
        scope.launch { under.loadChapters(phone!!) }
        pages.add(Page("Transcript", transcript = TranscriptPage(under, hit.transcriptId, hit.passage)))
    }
    fun openPlaylist(id: String) = run {
        val playlist = phone!!.playlist(id)
        pages.add(Page(playlist.name, playlist = PlaylistPage(playlist)))
    }
    fun openCollection(id: String) = run {
        val collection = phone!!.collection(id)
        pages.add(Page(collection.name, collection = CollectionPage(collection)))
    }
    fun openSeries(id: String) = run {
        val series = phone!!.series(id)
        pages.add(Page(series.name, series = SeriesPage(series)))
    }
    fun openAuthor(id: String, library: String?) = run {
        val author = phone!!.author(id, library)
        pages.add(Page(author.name, author = AuthorPage(author, library)))
    }
    fun open(video: Video) {
        chosen()
        pages.lastOrNull()?.opened = video.id
        video.impression?.let { shown -> scope.launch {
            try { phone?.opened(shown) }
            catch (e: CancellationException) { throw e }
            catch (_: Exception) { /* Only a count is lost. */ }
        } }
        if (video.kind == "audiobook") openBook(video.id) else run {
            val detail = phone!!.detail(video.id)
            pages.add(Page(detail.title, detail))
        }
    }
    fun openPerson(id: String) = run {
        chosen()
        val person = phone!!.person(id)
        pages.add(Page(person.name, person = PersonPage(person)))
    }
    fun openFilms(collection: Long) = run {
        val films = phone!!.films(collection)
        pages.add(Page(films.name, films = FilmsPage(films)))
    }
    /** [edition]: a file of the one to play (D158). [list]: the playlist it plays from (D189). */
    fun watchHere(video: Video, edition: String?, list: List<Video>) = run {
        val api = phone!!
        // On a metered network an HEVC film is converted too, so that it comes in several sizes and follows the connection.
        val caps = if (!transport.files().metered()) plays(files = false) else if (hevcChip) PLAIN_HEVC_CAPS else PLAIN_CAPS
        val plan = keep?.plan(video.id, edition) ?: api.plan(video.id, file = edition, caps = caps)
        val reports = PlaybackReports(api, plan, keep, edition, caps, list)
        val order = Mutex()
        suspendCancellableCoroutine<Unit> { finished ->
            fun inOrder(block: suspend () -> Unit) {
                scope.launch { order.withLock { if (finished.isActive) block() } }
            }
            fun stoppedByAdmin() { error = "Playback was stopped by an administrator." }
            fun change(done: (Plan?) -> Unit, block: suspend () -> Plan?) = inOrder {
                try { done(block()) }
                catch (e: CancellationException) { throw e }
                catch (_: StoppedByAdmin) { stoppedByAdmin(); transport.close() }
                catch (_: Exception) { done(null) }
            }
            transport.play(origin, reports.plan, object : Viewing {
                override fun report(position: Long, stopped: Boolean, failed: Boolean) = inOrder {
                    var admin = false
                    try { admin = reports.event(position, stopped, failed) }
                    catch (e: CancellationException) { throw e }
                    catch (_: Exception) { error = "Could not save playback progress." }
                    if (admin) {
                        stoppedByAdmin()
                        if (!stopped) transport.close()
                    }
                    if (stopped) {
                        if (failed && !admin) error = "Playback failed. Check the connection and try again."
                        finished.resume(Unit)
                    }
                }
                override fun audio(streamIndex: Int, position: Long, done: (Plan?) -> Unit) =
                    change(done) { reports.audio(streamIndex, position) }
                override fun again(position: Long, done: (Plan?) -> Unit) =
                    change(done) { reports.again(position) }
                override fun next(position: Long, done: (Plan?) -> Unit) =
                    change(done) { reports.next(position) }
            })
        }
        personal?.changed()
        pages.lastOrNull()?.takeIf { it.detail?.id == video.id }?.detail = api.detail(video.id)
    }
    fun watch(video: Video, edition: String?, list: List<Video> = emptyList()) {
        val page = pages.lastOrNull()
        // A TV plays the edition that was picked, not the one on this phone.
        remote?.takeIf { it.tv != null }?.watch(video, page?.playlist?.playlist?.id?.takeIf { list.isNotEmpty() }, page?.edition?.takeIf { page.detail?.id == video.id })
            ?: watchHere(video, edition, list)
    }
    fun watch(channel: Channel) { chosen(); remote?.takeIf { it.tv != null }?.tune(channel) ?: transport.watch(LiveTv(phone!!, origin, channel, scope)) }
    fun openTvs() { pages.add(Page("TV", tvs = true)) }
    /** What a TV shows, whole: a poster, a cover or a logo. */
    val far: @Composable (String, Modifier) -> Unit = { path, modifier ->
        val image by artwork("tv", path, load = phone!!::artwork)
        image?.let { Image(it, null, modifier, contentScale = ContentScale.Fit) }
    }
    fun listen(station: Station) {
        chosen()
        if (radio?.station?.id != station.id) { closePlayer(); radio = RadioPlayer(phone!!, station, origin, transport.speaker(), scope) }
        if (radio?.playing == false && radio?.tuning == false) radio?.play()
    }
    /** The player that is open, or a new one in place of whatever else plays. */
    fun songs(): MusicPlayer {
        chosen()
        if (music == null) { closePlayer(); music = MusicPlayer(phone!!, origin, transport.speaker(), scope, local = { keep?.song(it) }, even = savedEven()) }
        return music!!
    }
    fun openAlbum(id: String) {
        chosen()
        if (pages.lastOrNull()?.album?.album?.id == id) return
        run {
            val album = phone!!.album(id)
            pages.add(Page(album.title, album = AlbumPage(album)))
        }
    }
    fun openKept(item: Kept) {
        if (item.album) openAlbum(item.id) else if (item.episode) openEpisode(item.id) else if (!item.video) openBook(item.id) else run {
            val detail = phone!!.detail(item.id).keptAs(item)
            pages.add(Page(detail.title, detail))
        }
    }
    fun openArtist(id: String) {
        chosen()
        if (pages.lastOrNull()?.artist?.artist?.id == id) return
        run {
            val artist = phone!!.artist(id)
            pages.add(Page(artist.name, artist = ArtistPage(artist)))
        }
    }
    fun openGenre(library: String, genre: String) {
        pages.add(Page(genre, music = MusicLibrary(phone!!, library, MusicFilter(genre = genre))))
    }
    fun openLibrary(library: Library) {
        val api = phone!!
        pages.add(when (library.kind) {
            "audiobooks" -> Page(library.name, books = BookLibrary(library.id))
            "podcasts" -> Page(library.name, shows = ShowLibrary(library.id))
            "music" -> Page(library.name, music = MusicLibrary(api, library.id))
            "livetv" -> Page(library.name, live = LivePage(library.id))
            "radio" -> Page(library.name, radio = RadioPage(library.id))
            else -> Page(library.name, library = LibraryTitles(library.id, { api.filters(library.id) }) { filter, after -> api.library(library.id, filter, after) })
        })
    }
    /** Home is under every tab, so leaving one starts it afresh. */
    fun show(tab: Tab) {
        if (tab == Tab.HOME && pages.isEmpty()) scope.launch { homeScroll.animateScrollToItem(0) }
        pages.clear(); error = ""
        when (tab) {
            Tab.HOME -> {}
            Tab.SEARCH -> pages.add(Page(tab.label, finder = Finder(phone!!::said, phone!!::search), tab = tab))
            Tab.LIVE -> home?.libraries.orEmpty().first { it.kind == "livetv" }.let { pages.add(Page(it.name, live = LivePage(it.id), tab = tab)) }
            Tab.DOWNLOADS -> pages.add(Page(tab.label, downloads = true, tab = tab))
            Tab.SETTINGS -> pages.add(Page(tab.label, tab = tab))
        }
    }
    fun disconnect() {
        closePlayer(); leave()
        origin = ""; profiles = null; selected = null; error = ""; phone = null; restored = false
        owners = transport.files().owners()
    }
    fun switchProfile() = run { profiles = phone!!.profiles() }
    fun openRequests() {
        // From a title found on Requests, go back to it.
        if (pages.getOrNull(pages.lastIndex - 1)?.requests == true) pages.removeAt(pages.lastIndex)
        else pages.add(Page("Requests", requests = true))
    }
    /** Opens [owner]'s downloads without asking the server for anything. */
    fun listenOffline(owner: Owner) {
        // The sign-in is never sent: every answer comes from the device.
        val api = Phone(token = "offline") { method, path, _, _ -> keep?.answer(method, path, null) ?: throw Unreachable() }
        offline = true; origin = owner.address; locked = null; pin = ""; error = ""
        phone = api; likes = Likes(api)
        keep = Keep(api, transport.files(), owner, origin, scope, plays = { plays(files = true) })
        pages.add(Page("Downloads", downloads = true))
    }
    fun leaveOffline() {
        closePlayer()
        offline = false; keep?.close(); keep = null; phone = null; origin = ""
        owners = transport.files().owners()
    }
    fun back() {
        error = ""; pin = ""
        when {
            selected != null -> selected = null
            profiles != null -> { profiles = null; if (!signed) { password = ""; restored = false; phone = null } }
            else -> { pages.removeAt(pages.lastIndex); if (offline && pages.isEmpty()) leaveOffline() }
        }
    }
    fun openWish(wish: Wish) { pages.add(Page(wish.title.title, wish = wish)) }
    val tiles = @Composable { LibraryTiles(home.opened, !busy, ::openLibrary) { path, modifier ->
        val image by artwork("wide", path, side = 800, load = phone!!::artwork)
        image?.let { Image(it, null, modifier, contentScale = ContentScale.Crop) }
    } }
    val places = @Composable { Places(!busy, { asking?.forgetPicks(); pages.add(Page("Discover", discover = true)) }, ::openRequests) }
    MaterialTheme(colorScheme = parlourColors, shapes = parlourShapes, typography = parlourType) {
        Surface(Modifier.fillMaxSize(), color = MaterialTheme.colorScheme.background) { BoxWithConstraints {
            val focus = LocalFocusManager.current
            val behind = pages.lastOrNull()?.detail?.widePicture
            if (behind != null) {
                val image by artwork("behind", behind, side = 1280, load = phone!!::artwork)
                image?.let { picture -> Backdrop(pages.last().scroll) { Image(picture, null, it, contentScale = ContentScale.Crop) } }
            }
            // The number keyboard has no key that closes it, so a tap beside the fields does.
            Box(Modifier.pointerInput(Unit) { detectTapGestures { focus.clearFocus() } }.windowInsetsPadding(WindowInsets.safeDrawing.only(WindowInsetsSides.Vertical)).imePadding()) {
            // On its side, an iPhone's camera takes some of it.
            val safe = WindowInsets.safeDrawing.asPaddingValues()
            val side = 18.dp + maxOf(safe.calculateLeftPadding(LayoutDirection.Ltr), safe.calculateRightPadding(LayoutDirection.Ltr))
            val columns = coverColumns(this@BoxWithConstraints.maxWidth - side * 2)
            // An iPad window's own buttons sit in the top corner, outside the safe area's count.
            val top = if (UIDevice.currentDevice.userInterfaceIdiom == UIUserInterfaceIdiomPad) 40.dp else 0.dp
            val above = if (behind == null) 0.dp else underPicture(this@BoxWithConstraints.maxWidth, this@BoxWithConstraints.maxHeight, safe.calculateTopPadding() + top + 56.dp)
            CompositionLocalProvider(LocalMargin provides side) { Column(Modifier.padding(top = top)) {
            Column(Modifier.padding(horizontal = side)) {
            // Above the list, so they stay in reach and in sight however far it is scrolled.
            if (profiles != null || pages.isNotEmpty() && pages.last().tab == null) TextButton(::back, Modifier.offset(x = (-12).dp), enabled = !busy) { if (offline && pages.size == 1) Text("Sign in") else { Icon(Icons.back, null, Modifier.size(20.dp)); Text("Back") } }
            if (busy) LinearProgressIndicator(Modifier.fillMaxWidth())
            if (error.isNotEmpty()) Text(error, Modifier.padding(vertical = 8.dp), color = MaterialTheme.colorScheme.error)
            }
            Pulled({ run { home = phone!!.home(); personal?.load(); asking?.news() } }.takeIf { signed && pages.isEmpty() }, busy, Modifier.weight(1f).fillMaxWidth()) {
            val list = if (profiles != null) profileScroll else pages.lastOrNull()?.scroll ?: homeScroll
            Dragged(list)
            LazyColumn(Modifier.fillMaxSize(), list,
                contentPadding = PaddingValues(side, if (pages.isEmpty() && !signed) 24.dp else 8.dp), verticalArrangement = Arrangement.spacedBy(PAGE_GAP)) {
                if (pages.isEmpty() || profiles != null) item { HomeHead(personal?.viewer.takeIf { profiles == null }, !busy, remote.takeIf { profiles == null }, ::openTvs) { show(Tab.SETTINGS) } }
                when {
                    profiles != null -> {
                        item { Profiles(profiles.orEmpty(), !busy) { viewer ->
                            pin = ""; selected = viewer.takeIf { it.hasPin }
                            if (!viewer.hasPin) run { enter(viewer) }
                        } }
                        selected?.let { viewer ->
                            item { OutlinedTextField(pin, { pin = it }, Modifier.fillMaxWidth(), enabled = !busy,
                                label = { Text("PIN for ${viewer.name}") }, singleLine = true, visualTransformation = PasswordVisualTransformation(),
                                keyboardOptions = KeyboardOptions(imeAction = ImeAction.Go), keyboardActions = KeyboardActions { if (pin.isNotEmpty()) run { enter(viewer) } }) }
                            item { Button({ run { enter(viewer) } }, Modifier.fillMaxWidth(), enabled = !busy && pin.isNotEmpty()) { Text("Continue") } }
                        }
                    }
                    pages.isNotEmpty() -> {
                        val page = pages.last()
                        val api = phone!!
                        val manage = webAdmin.takeIf { api.admin && !offline }
                        val acts = likes?.let { MusicActs(api, it, music, { songs, index, shuffle -> if (songs.isNotEmpty()) songs().play(songs, index, shuffle) },
                            { songs, next -> songs().add(songs, next) }, ::openAlbum, ::openArtist, ::openGenre, { pages.add(Page("Lyrics", lyrics = LyricsPage())) }, keep, ::removeDownload) { change -> run(change) } }
                        page.detail?.let { video ->
                            val edition = video.edition(page.edition, keep, offline)
                            detail(api, video, above, edition, { page.edition = it }, page.next, page.related, personal?.feedback?.get(video.id), !busy, { one -> watch(one, edition?.fileId?.takeIf { one.id == video.id }) }, ::open, ::openPerson, ::openFilms,
                                { played, favorite -> run { page.detail = video.copy(userState = api.mark(video.id, played, favorite)); personal?.changed() } },
                                { signal -> run { personal?.rate(video.id, signal) } }, offline, remote, ::openTvs) {
                                    keep?.let { if (video.kind == "series") NextDownloads(it, video) else DownloadLine(it, video.id, false, video.keptTitle, video.keptBy, ::removeDownload, video = true, edition = edition) }
                                }
                        }
                            ?: page.book ?: page.show ?: page.episode ?: page.transcript ?: page.playlist ?: page.collection ?: page.series ?: page.author ?: page.wish ?: page.programme ?: page.person ?: page.films ?: page.album ?: page.artist ?: page.takeIf { it.nowPlaying } ?: page.lyrics ?: page.boost ?: page.takeIf { it.tvs } ?: item { Text(page.title, style = MaterialTheme.typography.headlineMedium) }
                        if (page.tvs) remote?.let { televisions(it, personal?.viewer?.name.orEmpty(), { chosen -> if (chosen.playing == null) pages.remove(page) }, far) }
                        page.library?.let { library(api, it, columns, !busy, ::openFilms, { lists(api, it.lists, !busy, ::openPlaylist, ::openCollection) { change -> run(change) } }, ::open) }
                        page.person?.let { person(api, it, columns, !busy, ::open) }
                        page.films?.let { films(api, it, columns, !busy, ::open) }
                        page.books?.let { bookLibrary(api, it, personal.rails, columns, !busy, { book -> openBook(book.id) }, ::openSeries, { author -> openAuthor(author, it.id) }, { lists(api, it.lists, !busy, ::openPlaylist, ::openCollection, manage) { change -> run(change) } }) { change -> run(change) } }
                        page.book?.let { open -> book(api, open, player?.takeIf { it.book.id == open.book.id }, !busy, ::openSeries,
                            { openAuthor(it, open.book.libraryId) }, { listen(open.book, it) }, { book ->
                                keep?.let { DownloadLine(it, book.id, false, book.title, book.byline, ::removeDownload) }
                            }, manage) { change -> run(change) } }
                        page.shows?.let { showLibrary(api, it, columns, !busy, ::openShow) { lists(api, it.lists, !busy, ::openPlaylist, ::openCollection) { change -> run(change) } } }
                        page.playlist?.let { playlist(api, it, !busy, ::openBook, ::openEpisode, ::open, { first, list -> watch(first, null, list) }, acts, { pages.remove(page) }) { change -> run(change) } }
                        page.collection?.let { collection(api, it, columns, !busy, manage, { pages.remove(page) }) { book -> openBook(book.id) } }
                        page.series?.let { series(api, it, columns, !busy, { book -> openBook(book.id) }) { author -> openAuthor(author, it.series.libraryId) } }
                        page.author?.let { author(api, it, columns, !busy, { book -> openBook(book.id) }, ::openSeries) }
                        page.listening?.let { listening(api, it, !busy, ::openBook, ::openEpisode, ::openShow) { change -> run(change) } }
                        page.preference?.let { part -> personal?.let { preferences(it, part, !busy) { change -> run(change) } } }
                        if (page.tab == Tab.SETTINGS) personal?.let { own -> settings(own.viewer, origin, !busy, { pages.add(Page(it.label, preference = it)) },
                            listOfNotNull(SettingsRow("Requests", Icons.inbox, ::openRequests),
                                SettingsRow("Your listening", Icons.chart) { pages.add(Page("Your listening", listening = ListeningPage())) }
                                    .takeIf { home?.libraries.orEmpty().any { it.kind == "audiobooks" || it.kind == "podcasts" } }),
                            manage?.let { { page -> it.open(page) } },
                            listOf(SettingsRow("Switch profile", Icons.people, ::switchProfile), SettingsRow("Change server", Icons.swap, ::disconnect))) }
                        asking?.let { asking ->
                            if (page.discover) discover(asking, transport::picture, !busy, ::openWish)
                            if (page.requests) requests(asking, !busy, manage?.let { { it.open("requests") } }, ::openWish) { change -> run(change) }
                            page.wish?.let { wish(api, it, asking, transport::picture, !busy, ::openRequests) { change -> run(change) } }
                        }
                        page.show?.let { show(api, it, !busy, { episode -> openEpisode(episode.id) }, { episode -> openEpisode(episode.id, play = true) }, boosts?.let { { to -> pages.add(Page("Boost", boost = BoostPage(to))) } }) { change -> run(change) } }
                        page.episode?.let { open -> episode(api, open, player?.takeIf { it.book.id == open.episode.id }, !busy, ::openShow,
                            { pages.add(Page("Transcript", transcript = TranscriptPage(open))) },
                            { from -> listen(open.episode.asBook(open.chapters.orEmpty()), from, open.episode) },
                            keep?.find(open.episode.id)?.copy != null,
                            { keep?.let { DownloadLine(it, open.episode.id, true, open.episode.title, open.episode.showTitle, ::removeDownload) } }, boosts?.let { { to -> pages.add(Page("Boost", boost = BoostPage(to))) } }) { change -> run(change) } }
                        page.boost?.let { open -> boosts?.let { boost(it, open) { pages.add(Page("What you've sent", payments = PaymentsPage())) } } }
                        page.payments?.let { payments(api, it, !busy) { change -> run(change) } }
                        if (page.downloads) keep?.let { downloads(it, offline, !busy, ::openKept, ::removeDownload) }
                        page.transcript?.let { reading ->
                            val open = reading.open
                            transcript(api, reading, page.scroll, player?.takeIf { it.book.id == open.episode.id }, !busy) { from ->
                                listen(open.episode.asBook(open.chapters.orEmpty()), from, open.episode)
                            }
                        }
                        page.finder?.let { search(api, it, columns, !busy, ::open, ::openShow, ::openSaid, ::openPerson, recent!!, { change -> run(change) }) { it.results?.let { found ->
                            if (acts != null) found.music?.let { hits -> musicFound(hits, acts, columns, !busy) }
                            liveFound(api, found, !busy, ::watch, ::listen)
                        } }
                            // A profile can leave them off Home.
                            if (it.query.isEmpty() && home.opened.isNotEmpty()) item(key = "libraries") { tiles() }
                        }
                        page.live?.let { live(api, it, !busy, ::watch) { channel, programme -> pages.add(Page(programme.title, programme = ProgrammePage(channel, programme))) } }
                        page.programme?.let { programme(api, it, !busy, ::watch) }
                        if (acts != null) {
                            page.music?.let { musicLibrary(it, acts, columns, !busy) { lists(api, it.lists, !busy, ::openPlaylist, ::openCollection) { change -> run(change) } } }
                            page.album?.let { album(it, acts, !busy) }
                            page.artist?.let { artist(it, acts, columns, !busy) }
                            if (page.nowPlaying) music?.let { nowPlaying(it, acts, !busy) }
                            page.lyrics?.let { open -> music?.let { lyrics(api, open, page.scroll, it) } }
                        }
                        page.radio?.let { radio(api, it, radio, !busy, ::listen) { change -> run(change) } }
                    }
                    signed -> {
                        val libraries = home.opened
                        asking?.let { news(it, !busy, ::openRequests) { change -> run(change) } }
                        if (libraries.isEmpty() || "libraries" !in personal.rails) item(key = "places") { places() }
                        home?.let { data ->
                            val heard = shelves?.takeIf { libraries.any { it.kind == "audiobooks" } }
                            val own = personal
                            if (listOf(data.continueWatching, data.nextUp, data.recentlyAdded, heard?.continueListening, own?.rows, onNow).all { it.isNullOrEmpty() })
                                item { Text("Nothing on Home yet.") }
                            own.rails.forEach { rail -> when (rail) {
                                "libraries" -> if (libraries.isNotEmpty()) item(key = rail) { tiles(); Spacer(Modifier.height(8.dp)); places() }
                                "continue_watching" -> wideShelf(phone!!, RAIL_LABELS.getValue(rail), data.continueWatching, !busy, ::open)
                                "next_up" -> shelf(phone!!, RAIL_LABELS.getValue(rail), data.nextUp, !busy, ::open)
                                "on_now" -> onNow(phone!!, onNow, !busy, { show(Tab.LIVE) }, ::watch)
                                "recently_added" -> shelf(phone!!, RAIL_LABELS.getValue(rail), data.recentlyAdded, !busy, ::open)
                                "latest" -> data.latest.orEmpty().forEach { shelf(phone!!, "Latest in ${it.libraryName}", it.items, !busy, ::open) { libraries.find { library -> library.id == it.libraryId }?.let(::openLibrary) } }
                                "recommendations" -> own?.let {
                                    genrePicks(it, !busy) { change -> run(change) }
                                    it.rows.forEach { row -> shelf(phone!!, row.title, row.items, !busy, ::open) }
                                }
                                else -> heard?.let { bookShelves(phone!!, it, listOf(rail), !busy, { book -> openBook(book.id) }, ::openSeries, { author -> openAuthor(author, null) }) { change -> run { change(); shelves = phone!!.shelves() } } }
                            } }
                        }
                    }
                    else -> {
                        if (owners.isNotEmpty()) item { Text("Downloads on this device", style = MaterialTheme.typography.headlineSmall) }
                        items(owners) { owner ->
                            SideButton({ if (owner.hasPin) { locked = owner; pin = ""; error = "" } else listenOffline(owner) }, Modifier.fillMaxWidth(), enabled = !busy) {
                                Text("${owner.name}’s downloads")
                            }
                            if (locked == owner) Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                                OutlinedTextField(pin, { pin = it }, Modifier.weight(1f), label = { Text("Profile PIN") }, singleLine = true, visualTransformation = PasswordVisualTransformation())
                                Button({
                                    val known = transport.load(owner.address)?.pinOf(owner.viewer)
                                    if (known == null) error = "Sign in once with the server to use this PIN here."
                                    else if (known != pin) error = "That PIN is not right."
                                    else listenOffline(owner)
                                }, enabled = pin.isNotEmpty()) { Text("Open") }
                            }
                        }
                        if (entries.isNotEmpty()) item { Text("Your servers", style = MaterialTheme.typography.headlineSmall) }
                        items(entries) { address ->
                            Row(verticalAlignment = Alignment.CenterVertically) {
                                SideButton({ run {
                                    val record = transport.load(address) ?: throw TransportError("Saved sign-in unavailable.")
                                    val active = resolvePhone(address, record) { transport.call(it, "server/identity") }
                                        ?: throw TransportError("No matching server is reachable.")
                                    val api = connect(active)
                                    val viewers = api.restore(record)
                                    password = ""; origin = active; phone = api; restored = true; saved = address
                                    choose(viewers)
                                } }, Modifier.weight(1f), enabled = !busy) { Text(address.removePrefix("https://")) }
                                TextButton({
                                    // Its downloads go with it, unless the same server is saved under another address.
                                    val server = transport.load(address)?.serverOf()
                                    if (!transport.store(address, null)) error = "Could not remove this sign-in."
                                    entries = transport.entries()
                                    if (server != null && entries.none { transport.load(it)?.serverOf() == server }) { transport.files().forget(server); Boosts.forget(purse, server) }
                                    owners = transport.files().owners(); locked = null
                                }, enabled = !busy) { Text("Forget") }
                            }
                        }
                        item { Text("Connect to a server", style = MaterialTheme.typography.headlineSmall) }
                        item { OutlinedTextField(origin, { origin = it }, Modifier.fillMaxWidth(), enabled = !busy, label = { Text("Server address") }, placeholder = { Text("https://media.example.org") }, singleLine = true) }
                        item { OutlinedTextField(name, { name = it }, Modifier.fillMaxWidth(), enabled = !busy, label = { Text("Username") }, singleLine = true) }
                        val ready = !busy && origin.isNotBlank() && name.isNotBlank() && password.isNotEmpty()
                        fun signIn() = run {
                            origin = phoneOrigin(origin)
                            val api = connect(origin)
                            phone = api; restored = false
                            choose(api.signIn(name, password))
                        }
                        item { OutlinedTextField(password, { password = it }, Modifier.fillMaxWidth(), enabled = !busy, label = { Text("Password") }, singleLine = true, visualTransformation = PasswordVisualTransformation(),
                            keyboardOptions = KeyboardOptions(imeAction = ImeAction.Go), keyboardActions = KeyboardActions { if (ready) signIn() }) }
                        item { Button(::signIn, Modifier.fillMaxWidth(), enabled = ready) { Text("Sign in") } }
                    }
                }
            }
            pages.lastOrNull()?.library?.takeIf { it.lettered }?.let { LetterIndex(it, Modifier.align(Alignment.CenterEnd)) }
            }
            Column(Modifier.padding(horizontal = side)) {
            remote?.takeIf { pages.lastOrNull()?.tvs != true || profiles != null }?.let { TvBar(it, ::openTvs.takeIf { profiles == null }, far) }
            // Its own page has the full controls.
            player?.takeIf { it.book.id != pages.lastOrNull()?.heard }?.let { playing ->
                fun open() { if (playing.episode == null) openBook(playing.book.id) else openEpisode(playing.book.id) }
                MiniPlayer(phone!!, playing, ::open.takeIf { profiles == null }, ::closePlayer)
            }
            radio?.let { MiniRadio(phone!!, it, ::closePlayer) }
            music?.takeIf { pages.lastOrNull()?.nowPlaying != true }?.let {
                // From its lyrics, go back to it.
                fun open() { if (pages.lastOrNull()?.lyrics != null) pages.removeAt(pages.lastIndex) else pages.add(Page("Now playing", nowPlaying = true)) }
                MiniMusic(phone!!, it, ::open.takeIf { profiles == null }, ::closePlayer)
            }
            // Out of the keyboard's way.
            if (signed && profiles == null && WindowInsets.ime.getBottom(LocalDensity.current) == 0) TabBar(tabs(home?.libraries.orEmpty()), pages.firstOrNull()?.tab ?: Tab.HOME, !busy, ::show)
            }
            } }
            }
        } }
    }
}

/** What `App.swift` answers for a 409 on a playback report (R21-04). */
private const val STOPPED_BY_ADMIN = "stopped-by-admin"

/** What it answers for a 503 to a HEAD: the audio is still being converted. */
private const val NOT_READY = "not-ready"

/** What it answers when the server gave no answer, and for a 404. */
private const val UNREACHABLE = "unreachable"
private const val GONE = "gone"

/** What it answers for a 412. */
private const val OTHER_PROFILE = "other-profile"
