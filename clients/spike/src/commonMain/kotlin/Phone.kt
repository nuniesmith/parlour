import kotlinx.coroutines.*
import kotlinx.serialization.json.*
import parlour.api.*

/** How many albums or songs one page of a list has. */
internal const val MUSIC_PAGE = 100

private val phoneWire = Json { ignoreUnknownKeys = true }

/** What every phone, tablet and Fire TV plays. The server converts the rest. */
internal const val PLAIN_CAPS = """{"caps":{"direct":[],"hls":{"video":["h264"],"audio":["aac"]}}}"""

/** The same, for a device whose chip plays HEVC: what the server converts may come in that (D191). */
internal const val PLAIN_HEVC_CAPS = """{"caps":{"hardware_hevc":true,"direct":[],"hls":{"video":["h264"],"audio":["aac"]}}}"""

internal fun phoneOrigin(input: String): String {
    val address = input.trim().trimEnd('/')
    return if ("://" in address) address else "https://$address"
}

internal fun List<Viewer>.automaticViewer() = singleOrNull()?.takeUnless { it.hasPin }

/** What signs a request: the app's [token], and the [profile] whose page asks, once one was chosen.
 *  The server answers as that profile or refuses, whatever was chosen since (D173). */
class Signed(val token: String, val profile: String?)

/** [client]: the server's name for the kind of device, which decides the formats it sends. */
/** [plays]: formats this device was found to play, beyond what every one of its [client]s does. Only music asks. */
/** [profile]: whose pages this serves. */
class Phone(private val client: String = "ios", private var token: String? = null, private val plays: () -> String = { "" }, val profile: String? = null,
            private val transport: suspend (method: String, path: String, body: String?, by: Signed?) -> String) {
    /** The same sign-in, for the pages of [profile]. */
    fun of(profile: String) = Phone(client, token, plays, profile, transport).also { it.admin = admin; it.server = server }

    private val musician get() = "client=$client" + plays().let { if (it.isEmpty()) "" else "&plays=$it" }
    private val app = if (client == "ios") "Parlour iOS" else "Parlour Android"

    private suspend fun request(method: String, path: String, body: String?, token: String?) =
        transport(method, path, body, token?.let { Signed(it, profile) })

    private suspend fun send(path: String, body: String?, token: String?) =
        request(if (body == null) "GET" else "POST", path, body, token)

    /** Whether to offer the web admin (D120). It only shows the button: the
     *  token is never an admin, and the web admin has its own sign-in. */
    var admin = false
        private set

    /** The server's identity, once known. */
    var server: String? = null
        private set

    suspend fun signIn(username: String, password: String, viewer: Viewer? = null, pin: String = ""): List<Viewer> {
        val body = buildJsonObject {
            put("username", username.trim())
            put("password", password)
            put("label", app)
            viewer?.let {
                put("profile_id", it.id)
                if (it.hasPin) put("pin", pin)
            }
        }
        val answer = send("auth/devices/sign-in", body.toString(), null)
        val result = phoneWire.decodeFromString<Login>(answer)
        if (viewer == null) {
            // Only this first answer names the account's role; the token's says false.
            admin = Json.parseToJsonElement(answer).jsonObject["user"]?.jsonObject
                ?.get("is_admin")?.jsonPrimitive?.booleanOrNull == true
            return requireNotNull(result.profiles)
        }
        token = requireNotNull(result.token).also { require(it.isNotBlank()) }
        return emptyList()
    }

    suspend fun home() = phoneWire.decodeFromString<Browse>(send("home", null, checkNotNull(token)))

    /** [large]: for a cover at the head of a page, a player or the lock screen (D166). */
    suspend fun poster(id: String, large: Boolean = false) = send(posterPath(id, large), null, checkNotNull(token))

    /** [path]: a picture the server named. */
    suspend fun artwork(path: String) = send(path, null, checkNotNull(token))

    suspend fun save(): String = buildJsonObject {
        put("identity", Json.parseToJsonElement(send("server/identity", null, null)).also { server = serverId(it) })
        put("addresses", Json.parseToJsonElement(send("server/addresses", null, checkNotNull(token))))
        put("token", token)
        put("admin", admin)
    }.toString()

    suspend fun restore(record: String): List<Viewer> {
        val saved = Json.parseToJsonElement(record).jsonObject
        token = saved.getValue("token").jsonPrimitive.content
        server = saved["identity"]?.let(::serverId)
        // Sign-ins saved before D120 don't say, so they get the button too.
        admin = saved["admin"]?.jsonPrimitive?.booleanOrNull ?: true
        return profiles()
    }

    /** Everyone this sign-in can be used as. */
    suspend fun profiles() = phoneWire.decodeFromString<List<Viewer>>(send("profiles", null, checkNotNull(token)))

    suspend fun select(viewer: Viewer, pin: String) {
        send("profiles/${viewer.id}/select", buildJsonObject {
            if (viewer.hasPin) put("pin", pin)
        }.toString(), checkNotNull(token))
    }

    /** The profile in use, with its preferences. */
    suspend fun viewer() = requireNotNull(phoneWire.decodeFromString<Me>(send("auth/me", null, checkNotNull(token))).activeProfile)

    suspend fun change(viewer: String, fields: JsonObject) = phoneWire.decodeFromString<Viewer>(
        request("PATCH", "profiles/$viewer", fields.toString(), checkNotNull(token)))

    suspend fun mark(id: String, played: Boolean? = null, favorite: Boolean? = null) = phoneWire.decodeFromString<UserState>(
        send("items/$id/mark", buildJsonObject { played?.let { put("played", it) }; favorite?.let { put("favorite", it) } }.toString(), checkNotNull(token)))

    /** Each title's signal: "up", "down" or "not_interested". */
    suspend fun feedback() = phoneWire.decodeFromString<Map<String, String>>(send("feedback", null, checkNotNull(token)))

    /** A null [signal] clears it. */
    suspend fun feedback(id: String, signal: String?) {
        if (signal == null) request("DELETE", "items/$id/feedback", null, checkNotNull(token))
        else request("PUT", "items/$id/feedback", buildJsonObject { put("signal", signal) }.toString(), checkNotNull(token))
    }

    /** Rows for Home, or one row related to [seed]. The server counts what it answers as served. */
    suspend fun recommendations(seed: String? = null) = phoneWire.decodeFromString<List<RecommendationRow>>(
        send("recommendations" + (seed?.let { "?seed=$it" } ?: ""), null, checkNotNull(token)))

    suspend fun opened(impression: String) { send("recommendations/$impression/open", "{}", checkNotNull(token)) }

    suspend fun genres() = phoneWire.decodeFromString<List<GenrePick>>(send("recommendations/genres", null, checkNotNull(token)))

    suspend fun genres(picks: List<String>) {
        request("PUT", "recommendations/genres", buildJsonArray { picks.forEach { add(it) } }.toString(), checkNotNull(token))
    }

    /** Worldwide picks; [kind] is "movie" or "series". */
    suspend fun discover(kind: String) = phoneWire.decodeFromString<List<DiscoverRow>>(send("discover/$kind", null, checkNotNull(token)))

    suspend fun titles(kind: String, query: String) = phoneWire.decodeFromString<TitleSearch>(
        send("requests/search?kind=$kind&q=${queryValue(query)}", null, checkNotNull(token)))

    suspend fun seasons(title: Long) = phoneWire.decodeFromString<List<Int>>(send("requests/seasons/$title", null, checkNotNull(token)))

    suspend fun requests() = phoneWire.decodeFromString<List<TitleRequest>>(send("requests", null, checkNotNull(token)))

    suspend fun request(kind: String, title: Long, seasons: List<Int>) {
        send("requests", buildJsonObject {
            put("kind", kind); put("tmdb_id", title); putJsonArray("seasons") { seasons.forEach { add(it) } }
        }.toString(), checkNotNull(token))
    }

    suspend fun requestBook(kind: String, title: String) {
        send("requests/books", buildJsonObject { put("kind", kind); put("title", title) }.toString(), checkNotNull(token))
    }

    /** Requests that became available. */
    suspend fun alerts() = phoneWire.decodeFromString<List<RequestAlert>>(send("requests/notifications", null, checkNotNull(token)))

    suspend fun dismiss(alerts: List<RequestAlert>) {
        request("DELETE", "requests/notifications", buildJsonArray { alerts.forEach { add(it.id) } }.toString(), checkNotNull(token))
    }

    /** One page of a library, starting after the title [after] (D111). */
    suspend fun library(id: String, filter: TitleFilter, after: String?) = phoneWire.decodeFromString<List<Video>>(
        send("libraries/$id/items?${filter.query}&limit=$LIBRARY_PAGE" + (after?.let { "&after=$it" } ?: ""), null, checkNotNull(token)))

    suspend fun filters(id: String) = phoneWire.decodeFromString<LibraryFilters>(
        send("libraries/$id/filters", null, checkNotNull(token)))

    suspend fun search(query: String) = phoneWire.decodeFromString<Browse>(
        send("search?q=${queryValue(query)}", null, checkNotNull(token)))

    suspend fun recentSearches() = phoneWire.decodeFromString<List<RecentSearch>>(send("search/recent", null, checkNotNull(token)))

    /** Puts [query] on top, and answers the list. */
    suspend fun searched(query: String) = phoneWire.decodeFromString<List<RecentSearch>>(
        send("search/recent", buildJsonObject { put("query", query) }.toString(), checkNotNull(token)))

    /** A null [id] forgets them all. */
    suspend fun forgetSearch(id: String?) { request("DELETE", "search/recent" + id?.let { "/$it" }.orEmpty(), null, checkNotNull(token)) }

    suspend fun detail(id: String) = phoneWire.decodeFromString<Video>(
        send("items/$id", null, checkNotNull(token)))

    /** What someone is in (D186). */
    suspend fun person(id: String) = phoneWire.decodeFromString<Person>(send("people/$id", null, checkNotNull(token)))

    /** A film and its sequels (D187). */
    suspend fun films(collection: Long) = phoneWire.decodeFromString<FilmCollection>(send("film-collections/$collection", null, checkNotNull(token)))

    /** The few episodes of a show this profile has yet to watch (D145). */
    internal suspend fun nextEpisodes(series: String) = phoneWire.decodeFromString<List<Video>>(
        send("items/$series/next-episodes", null, checkNotNull(token)))

    /** [audio]: the `stream_index` of the track to play (D121). [file]: one of the edition's (D158).
     *  [part]: which of its parts (D159). [caps]: what this device plays as it is. */
    suspend fun plan(id: String, audio: Int? = null, file: String? = null, part: Int? = null, caps: String = PLAIN_CAPS): Plan {
        val plan = phoneWire.decodeFromString<Plan>(send("items/$id/playback-info?client=$client" + audio?.let { "&audio=$it" }.orEmpty() +
            file?.let { "&file_id=$it" }.orEmpty() + part?.let { "&part=$it" }.orEmpty(), caps, checkNotNull(token)))
        require(plan.itemId == id && plan.streamKind == "hls" && plan.streamUrl.startsWith("/api/v1/"))
        return plan
    }

    suspend fun shelves(library: String? = null) = phoneWire.decodeFromString<Shelves>(
        send("audiobooks/home" + (library?.let { "?library_id=$it" } ?: ""), null, checkNotNull(token)))

    suspend fun books(library: String, query: String, sort: String) = phoneWire.decodeFromString<List<Book>>(
        send("audiobooks?library_id=$library&sort=$sort" + (if (query.isEmpty()) "" else "&q=${queryValue(query)}"),
            null, checkNotNull(token)))

    suspend fun book(id: String) = phoneWire.decodeFromString<Book>(
        send("audiobooks/$id?client=$client", null, checkNotNull(token)))

    suspend fun shows(library: String, query: String) = phoneWire.decodeFromString<List<Show>>(
        send("podcasts?library_id=$library" + (if (query.isEmpty()) "" else "&q=${queryValue(query)}"), null, checkNotNull(token)))

    suspend fun show(id: String) = phoneWire.decodeFromString<Show>(send("podcasts/$id?client=$client", null, checkNotNull(token)))

    suspend fun episode(id: String) = phoneWire.decodeFromString<Episode>(
        send("podcast-episodes/$id?client=$client", null, checkNotNull(token)))

    suspend fun chapters(episode: String) = phoneWire.decodeFromString<EpisodeChapters>(
        send("podcast-episodes/$episode/chapters", null, checkNotNull(token))).chapters

    suspend fun transcript(id: String) = phoneWire.decodeFromString<TranscriptText>(
        send("podcast-transcripts/$id", null, checkNotNull(token))).passages

    /** Reports a payment this phone made (D54). */
    internal suspend fun paid(boost: Boost) {
        send("value/payments", buildJsonObject {
            put("id", boost.id); put("podcast_id", boost.show); put("episode_id", boost.episode)
            put("show_title", boost.showTitle); put("episode_title", boost.episodeTitle); put("action", boost.action)
            put("sats", boost.paid); put("paid", boost.count(Share.PAID)); put("failed", boost.count(Share.FAILED))
            put("unconfirmed", boost.count(Share.UNCONFIRMED)); put("message", boost.message)
            put("sent_at", isoTime(boost.at * 1000))
        }.toString(), checkNotNull(token))
    }

    /** What the profile paid, newest first. [after]: the last one shown. */
    suspend fun payments(after: Payment? = null) = phoneWire.decodeFromString<Payments>(
        send("value/payments" + (after?.let { "?before=${queryValue(it.sentAt)}&before_id=${it.id}" } ?: ""), null, checkNotNull(token)))

    /** The episodes whose transcripts say [query]. */
    suspend fun said(query: String) = phoneWire.decodeFromString<List<TranscriptHit>>(
        send("podcasts/transcript-search?q=${queryValue(query)}", null, checkNotNull(token)))

    /** The profile's playlists, marking those that hold [item] or [episode]. */
    suspend fun playlists(library: String, item: String? = null, episode: String? = null) = phoneWire.decodeFromString<List<Playlist>>(
        send("playlists?library_id=$library" + (item?.let { "&item_id=$it" } ?: "") + (episode?.let { "&episode_id=$it" } ?: ""), null, checkNotNull(token)))

    suspend fun playlist(id: String) = phoneWire.decodeFromString<Playlist>(send("playlists/$id?$musician", null, checkNotNull(token)))

    suspend fun createPlaylist(library: String, name: String) = phoneWire.decodeFromString<Playlist>(
        send("playlists", buildJsonObject { put("library_id", library); put("name", name) }.toString(), checkNotNull(token)))

    /** An empty [description] clears it. */
    suspend fun renamePlaylist(id: String, name: String, description: String) {
        request("PATCH", "playlists/$id", buildJsonObject { put("name", name); put("description", description) }.toString(), checkNotNull(token))
    }

    suspend fun deletePlaylist(id: String) { request("DELETE", "playlists/$id", null, checkNotNull(token)) }

    /** [item]: a book, a song, a film or an episode. An [album], a season or a show adds what isn't in it yet. */
    suspend fun addToPlaylist(id: String, item: String?, episode: String?, album: String? = null) {
        send("playlists/$id/items", buildJsonObject { item?.let { put("item_id", it) }; episode?.let { put("episode_id", it) }; album?.let { put("album_id", it) } }.toString(), checkNotNull(token))
    }

    /** [entries]: every entry's id, in the new order. */
    suspend fun orderPlaylist(id: String, entries: List<String>) {
        request("PUT", "playlists/$id/items", buildJsonObject { putJsonArray("items") { entries.forEach { add(it) } } }.toString(), checkNotNull(token))
    }

    /** Whether the playlist went too: it does with its last entry. */
    suspend fun removeFromPlaylist(id: String, entry: String) = phoneWire.decodeFromString<EntryRemoved>(
        request("DELETE", "playlists/$id/items/$entry", null, checkNotNull(token))).playlistDeleted

    suspend fun collections(library: String) = phoneWire.decodeFromString<List<BookCollection>>(
        send("collections?library_id=$library", null, checkNotNull(token)))

    suspend fun collection(id: String) = phoneWire.decodeFromString<BookCollection>(send("collections/$id", null, checkNotNull(token)))

    suspend fun series(library: String, query: String) = phoneWire.decodeFromString<List<Series>>(
        send("series?library_id=$library" + (if (query.isEmpty()) "" else "&q=${queryValue(query)}"), null, checkNotNull(token)))

    suspend fun series(id: String) = phoneWire.decodeFromString<Series>(send("series/$id", null, checkNotNull(token)))

    suspend fun authors(library: String, query: String) = phoneWire.decodeFromString<List<Author>>(
        send("authors?library_id=$library" + (if (query.isEmpty()) "" else "&q=${queryValue(query)}"), null, checkNotNull(token)))

    /** With only their books in [library], when it is given. */
    suspend fun author(id: String, library: String?) = phoneWire.decodeFromString<Author>(
        send("authors/$id" + (library?.let { "?library_id=$it" } ?: ""), null, checkNotNull(token)))

    suspend fun albums(library: String, query: String = "", sort: String = "title", genre: String? = null, offset: Int = 0) = phoneWire.decodeFromString<List<Album>>(
        send("music/albums?library_id=$library&sort=$sort&limit=$MUSIC_PAGE&offset=$offset" + about(query) + (genre?.let { "&genre=${queryValue(it)}" } ?: ""), null, checkNotNull(token)))

    internal fun albumPath(id: String) = "music/albums/$id?$musician"

    suspend fun album(id: String) = phoneWire.decodeFromString<Album>(send(albumPath(id), null, checkNotNull(token)))

    suspend fun artists(library: String, query: String = "") = phoneWire.decodeFromString<List<MusicArtist>>(
        send("music/artists?library_id=$library" + about(query), null, checkNotNull(token)))

    suspend fun artist(id: String) = phoneWire.decodeFromString<MusicArtist>(send("music/artists/$id", null, checkNotNull(token)))

    suspend fun musicGenres(library: String) = phoneWire.decodeFromString<List<MusicGenre>>(send("music/genres?library_id=$library", null, checkNotNull(token)))

    /** Songs ready to play. [sort]: "title", "random", "played" or "most_played". */
    suspend fun songs(library: String, query: String = "", sort: String = "title", liked: Boolean = false, genre: String? = null, offset: Int = 0) =
        songs("library_id=$library&sort=$sort&limit=$MUSIC_PAGE&offset=$offset" + about(query) + (if (liked) "&liked=true" else "") + (genre?.let { "&genre=${queryValue(it)}" } ?: ""))

    /** An artist's songs, album by album, or [shuffled]. */
    suspend fun songsBy(artist: String, shuffled: Boolean) = songs("artist_id=$artist" + if (shuffled) "&sort=random" else "")

    /** The same song again, with a new address. */
    suspend fun song(id: String) = songs("ids=$id").firstOrNull() ?: throw Gone()

    suspend fun lyrics(song: String) = phoneWire.decodeFromString<TranscriptText>(send(lyricsPath(song), null, checkNotNull(token))).passages

    private suspend fun songs(which: String) = phoneWire.decodeFromString<List<Song>>(send("music/tracks?$which&$musician", null, checkNotNull(token)))

    private fun about(query: String) = if (query.isBlank()) "" else "&q=${queryValue(query.trim())}"

    /** One report of a song. The server counts the play when it stops. */
    suspend fun heard(song: Song, position: Long, length: Long, session: String?, stopped: Boolean = false): String {
        val event = if (session == null) "start" else if (stopped) "stopped" else "progress"
        val answer = send("playback/$event", buildJsonObject {
            put("item_id", song.id); put("file_id", song.fileId); put("position_ms", position)
            if (length > 0) put("duration_ms", length)
            if (session == null) put("client_name", app) else put("session_id", session)
        }.toString(), checkNotNull(token))
        return session ?: phoneWire.decodeFromString<Started>(answer).sessionId
    }

    /** Days are counted in [zone], such as "America/Toronto". */
    suspend fun listening(zone: String) = phoneWire.decodeFromString<ListeningStats>(
        send("listening/stats?tz=${queryValue(zone)}", null, checkNotNull(token)))

    /** Newest first; [before] is the last page's `next_before`. */
    suspend fun sessions(before: String? = null) = phoneWire.decodeFromString<SessionPage>(
        send("listening/sessions?limit=30" + (before?.let { "&before=${queryValue(it)}" } ?: ""), null, checkNotNull(token)))

    /** The channels the profile may watch, in channel order. */
    suspend fun channels(library: String) = phoneWire.decodeFromString<List<Channel>>(
        send("livetv/channels?library=$library", null, checkNotNull(token)))

    /** Channels with something on, for Home (D164). */
    suspend fun onNow() = phoneWire.decodeFromString<List<Channel>>(send("livetv/on-now", null, checkNotNull(token)))

    /** One channel, with channel up and down. */
    suspend fun channel(id: String) = phoneWire.decodeFromString<Channel>(send("livetv/channels/$id", null, checkNotNull(token)))

    suspend fun guide(library: String, span: LongRange) = phoneWire.decodeFromString<GuideGrid>(
        send("livetv/guide?library=$library&from=${queryValue(isoTime(span.first))}&to=${queryValue(isoTime(span.last))}", null, checkNotNull(token)))

    suspend fun programme(id: String) = phoneWire.decodeFromString<Programme>(send("livetv/programmes/$id", null, checkNotNull(token)))

    /** Starts a channel or a station. This can take the server 45 s. [convert]: this device
     *  can't decode it as it is (D151). */
    suspend fun live(channel: String, convert: Boolean = false): LivePlan {
        val plan = phoneWire.decodeFromString<LivePlan>(send("livetv/channels/$channel/playback-info?client=$client" + if (convert) "&convert=true" else "", null, checkNotNull(token)))
        require(plan.channelId == channel && plan.streamUrl.startsWith("/api/v1/"))
        return plan
    }

    /** One report of a live session: no place is saved. Answers its id. */
    suspend fun watched(channel: String, session: String?, stopped: Boolean = false): String {
        val event = if (session == null) "start" else if (stopped) "stopped" else "progress"
        val answer = send("playback/$event", buildJsonObject {
            put("channel_id", channel); put("position_ms", 0)
            if (session == null) put("client_name", app) else put("session_id", session)
        }.toString(), checkNotNull(token))
        return session ?: phoneWire.decodeFromString<Started>(answer).sessionId
    }

    suspend fun stations(library: String) = phoneWire.decodeFromString<List<Station>>(
        send("radio/stations?library=$library", null, checkNotNull(token)))

    suspend fun onAir(station: String) = phoneWire.decodeFromString<OnAir>(send("radio/stations/$station/now-playing", null, checkNotNull(token)))

    suspend fun star(station: String, favourite: Boolean) {
        request(if (favourite) "PUT" else "DELETE", "radio/stations/$station/favourite", null, checkNotNull(token))
    }

    /** This profile's TVs that are on, and what they play (D190). */
    suspend fun televisions() = phoneWire.decodeFromString<List<Tv>>(send("televisions", null, checkNotNull(token)))

    /** Has a TV do something. Answers once it did, or fails after five seconds. */
    suspend fun order(tv: String, order: TvOrder) = phoneWire.decodeFromString<Tv>(
        send("televisions/$tv/orders", phoneWire.encodeToString(order), checkNotNull(token)))

    /** As a TV: says what plays, and waits up to 15 seconds for something to do. [done]: the last order it did. */
    suspend fun listen(name: String, playing: TvPlaying?, done: String?) = phoneWire.decodeFromString<TvTold>(send("televisions/listen", buildJsonObject {
        put("name", name)
        playing?.let { put("playing", phoneWire.encodeToJsonElement(it)) }
        put("done", done)
    }.toString(), checkNotNull(token))).order

    /** A picture by the address the server gave for it. */
    suspend fun picture(url: String): String {
        require(url.startsWith("/api/v1/"))
        return send(url.removePrefix("/api/v1/"), null, checkNotNull(token))
    }

    /** Whether a track's AAC copy is made; asking has the server make it. */
    suspend fun ready(streamUrl: String): Boolean = try {
        request("HEAD", streamUrl.removePrefix("/api/v1/"), null, null)
        true
    } catch (_: NotReady) { false }

    /** An answer as the server gave it. */
    internal suspend fun text(path: String) = send(path, null, checkNotNull(token))

    /** What to fetch to keep a book, an episode or an [album] on this device (API-AUDIO §7.2). */
    suspend fun manifest(id: String, episode: Boolean, album: Boolean = false) = phoneWire.decodeFromString<DownloadManifest>(
        send(if (album) "music/albums/$id/download?$musician" else "${heard(id, episode)}/download?client=$client", null, checkNotNull(token)))

    /** The same for a film or an episode of a show (D141). [plays] is the device's report of the
     *  files it plays. [file]: one of the edition's (D158). Asking can have the server start a copy. */
    internal suspend fun videoManifest(id: String, plays: String, file: String? = null) = phoneWire.decodeFromString<DownloadManifest>(
        send("items/$id/download?client=$client" + file?.let { "&file_id=$it" }.orEmpty(), plays, checkNotNull(token)))

    /** Has the server download an episode it only streams, so there is a file to keep (D140). */
    internal suspend fun fetch(episode: String) { send("podcast-episodes/$episode/download", "{}", checkNotNull(token)) }

    /** Places reached without the server; the newer one wins there (§7.3). */
    internal suspend fun replay(places: List<Place>) = phoneWire.decodeFromString<ReplayAnswer>(send("sync/progress", buildJsonObject {
        putJsonArray("progress") { places.forEach { place -> addJsonObject {
            put(if (place.episode) "episode_id" else "item_id", place.id); put("position_ms", place.position)
            place.file?.let { put("file_id", it) }
            if (place.finished) put("finished", true)
            put("client_updated_at", isoTime(place.at))
        } } }
    }.toString(), checkNotNull(token))).results

    /** Listens recorded without the server (§7.4). Sending one again is safe. */
    internal suspend fun upload(listens: List<Listen>) { send("listening/sessions", buildJsonObject {
        putJsonArray("sessions") { listens.forEach { listen -> addJsonObject {
            put("id", listen.id); put(if (listen.episode) "episode_id" else "item_id", listen.item)
            put("started_at", isoTime(listen.started)); put("ended_at", isoTime(listen.ended))
            put("start_position_ms", listen.from); put("position_ms", listen.to)
            if (listen.length > 0) put("duration_ms", listen.length)
            put("listened_ms", listen.listened); put("client_name", app)
        } } }
    }.toString(), checkNotNull(token)) }

    private fun heard(id: String, episode: Boolean) = (if (episode) "podcast-episodes/" else "audiobooks/") + id

    /** Writes only what is given. [episode]: [id] is a podcast episode's. */
    suspend fun progress(id: String, position: Long? = null, finished: Boolean? = null, hidden: Boolean? = null, episode: Boolean = false) =
        phoneWire.decodeFromString<BookProgress>(request("PUT", "${heard(id, episode)}/progress", buildJsonObject {
            position?.let { put("position_ms", it) }
            finished?.let { put("finished", it) }
            hidden?.let { put("hidden", it) }
        }.toString(), checkNotNull(token)))

    suspend fun startOver(id: String, episode: Boolean = false) { request("DELETE", "${heard(id, episode)}/progress", null, checkNotNull(token)) }

    suspend fun bookmarks(id: String) = phoneWire.decodeFromString<List<Bookmark>>(
        send("audiobooks/$id/bookmarks", null, checkNotNull(token)))

    suspend fun addBookmark(id: String, position: Long, title: String) {
        send("audiobooks/$id/bookmarks", buildJsonObject {
            put("position_ms", position); put("title", title)
        }.toString(), checkNotNull(token))
    }

    suspend fun renameBookmark(id: String, bookmark: String, title: String) {
        request("PATCH", "audiobooks/$id/bookmarks/$bookmark", buildJsonObject { put("title", title) }.toString(), checkNotNull(token))
    }

    suspend fun deleteBookmark(id: String, bookmark: String) {
        request("DELETE", "audiobooks/$id/bookmarks/$bookmark", null, checkNotNull(token))
    }

    /** One listening report (API-AUDIO §6.1). Answers the session to report
     *  to from now on: the server may have opened a new one. */
    suspend fun listened(book: Book, position: Long, listened: Long, session: String?, stopped: Boolean = false, episode: Boolean = false): String? {
        val event = if (session == null) "start" else if (stopped) "stopped" else "progress"
        val answer = send("playback/$event", buildJsonObject {
            put(if (episode) "episode_id" else "item_id", book.id); put("position_ms", position)
            if (book.durationMs > 0) put("duration_ms", book.durationMs)
            if (session == null) put("client_name", app)
            else { put("session_id", session); put("listened_ms", listened) }
        }.toString(), checkNotNull(token))
        return if (stopped) null else phoneWire.decodeFromString<Started>(answer).sessionId
    }

    /** [moved]: false when the player still stands where it last reported. The saved place then stays as it is. */
    suspend fun report(plan: Plan, position: Long, session: String? = null, stopped: Boolean = false, moved: Boolean = true): String {
        val event = if (session == null) "start" else if (stopped) "stopped" else "progress"
        val body = buildJsonObject {
            put("item_id", plan.itemId); put("file_id", plan.fileId); put("position_ms", position)
            if (!moved) put("moved", false)
            plan.durationMs?.let { put("duration_ms", it) }
            plan.transcodeId?.let { put("transcode_id", it) }
            if (session == null) put("client_name", app) else put("session_id", session)
        }
        val result = send("playback/$event", body.toString(), checkNotNull(token))
        return session ?: phoneWire.decodeFromString<Started>(result).sessionId
    }
}

/** R21-03: one title's reports, in order. The session starts with the
 *  player's first report that isn't a stop, so leaving before playback
 *  (the caption picker's Cancel, a failed open) reports nothing and
 *  counts no play. What [keep] has plays from the device, also without
 *  the server. [edition]: a file of the one that was chosen (D158).
 *  [caps]: what this device plays as it is. [list]: the playlist it plays from (D189). */
class PlaybackReports(private val phone: Phone, plan: Plan, private val keep: Keep? = null, private var edition: String? = null, private var caps: String = PLAIN_CAPS,
                      private val list: List<Video> = emptyList(), private val clock: () -> Long = ::wallClock) {
    var plan = plan.within(list)
        private set
    private var session: String? = null
    /** The first report, until it is answered. Sent again, the server would count another viewing. */
    private var starting: Deferred<String>? = null
    private var begun = false
    private var stoppedByAdmin = false
    /** The file and the place in it that were last saved. A player that stands still, or is closed
     *  hours later, doesn't save it again: another device may have moved on since. */
    private var saved: Pair<String, Long>? = null
    /** Where the stream last broke off, and when. */
    private var broke: Pair<Long, Long>? = null

    /** Reports one player event. Returns true once an admin has stopped
     *  the session (R21-04): the player closes, offers no retry, and
     *  nothing more is reported. A failed player asks the server first,
     *  because a stop revokes the stream and looks like a media error. */
    suspend fun event(position: Long, stopped: Boolean, failed: Boolean = false): Boolean {
        val here = plan.fileId to position
        val moved = here != saved
        val keep = keep?.takeIf { plan.kept } ?: return tell(position, moved, stopped, failed).also { if (session != null) saved = here }
        if (stoppedByAdmin) return true
        if (!begun && stopped) return false
        begun = true
        // On the device first. The server hears it now, or from Keep.push() later.
        if (moved) { keep.at(plan, position); saved = here }
        try {
            val admin = withTimeoutOrNull(5000) { tell(position, moved, stopped, failed) } ?: return false
            if (session != null && moved) keep.told(plan.itemId, position)
            return admin
        } catch (e: kotlinx.coroutines.CancellationException) { throw e }
        catch (_: Gone) { session = null }
        catch (_: Exception) { /* It plays on without the server. */ }
        return false
    }

    private suspend fun tell(position: Long, moved: Boolean, stopped: Boolean, failed: Boolean): Boolean {
        if (stoppedByAdmin) return true
        val current = session ?: run {
            val first = starting == null
            if (first && stopped) return false
            // It goes on when nobody waits for it any longer.
            val start = starting ?: CoroutineScope(currentCoroutineContext().minusKey(Job)).async { phone.report(plan, position, moved = moved) }.also { starting = it }
            val id = try { start.await() } finally { if (start.isCompleted) starting = null }
            session = id
            if (first) return false
            id
        }
        if (!stopped || failed) {
            try {
                phone.report(plan, position, current, moved = moved)
            } catch (_: StoppedByAdmin) {
                // The server saved the position with its 409.
                stoppedByAdmin = true
                return true
            } catch (e: kotlinx.coroutines.CancellationException) { throw e }
            catch (e: Exception) {
                if (!stopped) throw e // Still send the final stop after a failed probe.
            }
        }
        if (stopped) phone.report(plan, position, current, true, moved)
        return false
    }

    /** Plays the same title with another audio track. The session goes on,
     *  so it counts no second play. The position is saved first: the
     *  server prepares the new stream from there. If this fails, the old
     *  stream still plays. */
    suspend fun audio(streamIndex: Int, position: Long): Plan {
        if (session != null && event(position, stopped = false)) throw StoppedByAdmin()
        return same(streamIndex)
    }

    /** Of a film in parts, this part again, wherever the saved place is. */
    private suspend fun same(audio: Int?) =
        phone.plan(plan.itemId, audio, if (plan.part != null) plan.fileId else edition, plan.part?.index, caps).within(list).also { plan = it }

    /** The stream broke off at [position]. The server ends a conversion that nobody asks for, as
     *  during a long pause, so it is asked for again. One that never began to play, or that breaks
     *  off at the same place at once, comes as what every phone plays from then on (D176). Null once
     *  that has failed too. */
    suspend fun again(position: Long): Plan? {
        if (plan.kept) return null
        if (session != null && event(position, stopped = false)) throw StoppedByAdmin()
        val now = clock()
        if (session == null || broke?.let { (place, at) -> position - place in 0..10_000 && now - at < 100_000 } == true) {
            if (caps == PLAIN_CAPS) return null
            caps = PLAIN_CAPS
        }
        broke = position to now
        return same(plan.audioStreamIndex)
    }

    /** Ends this title, or this part of a film, at [position] and opens the next. A lost stop
     *  report doesn't keep the viewer from it. */
    suspend fun next(position: Long): Plan {
        val part = plan.nextPart
        val next = if (part == null) checkNotNull(plan.nextEpisode) else null
        if (stoppedByAdmin) throw StoppedByAdmin()
        try { event(position, stopped = true) }
        catch (e: kotlinx.coroutines.CancellationException) { throw e }
        catch (_: Exception) {}
        session = null; starting = null; begun = false
        if (next == null) return phone.plan(plan.itemId, plan.audioStreamIndex, part!!.fileId, part.index, caps).within(list).also { plan = it }
        edition = null
        return (keep?.plan(next.id) ?: phone.plan(next.id, caps = caps)).within(list).also { plan = it }
    }
}

/** Plays from a file on this device. The server can also stream one whole, as an address. */
val Plan.kept get() = !streamUrl.startsWith("/api/v1/")

/** A progress report answered 409: an administrator stopped this
 *  playback session and revoked its stream (R21-04). */
class StoppedByAdmin : Exception("Playback was stopped by an administrator.")

/** A request that failed, in words to show. */
open class TransportError(message: String) : Exception(message)

/** The server didn't answer. */
class Unreachable : TransportError("Could not reach Parlour. Check the address and connection.")

/** The server no longer has it, or not for this profile. */
class Gone : TransportError("That is no longer on the server.")

/** This sign-in is on another profile than the one a request named (D173). */
class OtherProfile : TransportError("Choose who is watching again.")

/** The server answered, and this profile can't have it. Any other failure is the server's or the
 *  network's trouble, and what is on the device stands in for it. */
internal val Exception.isRefusal get() = this is Gone || this is OtherProfile

internal fun serverId(identity: JsonElement) = identity.jsonObject["server_id"]?.jsonPrimitive?.contentOrNull

/** A 503 to [Phone.ready]: the server is still making the copy. */
class NotReady : Exception("Not ready yet.")

suspend fun resolvePhone(initial: String, record: String, probe: suspend (String) -> String): String? {
    val data = Json.parseToJsonElement(record).jsonObject
    return Server(phoneWire.decodeFromJsonElement(data.getValue("identity")),
        phoneWire.decodeFromJsonElement(data.getValue("addresses")), initial).resolve { address ->
        try { phoneWire.decodeFromString<ServerIdentity>(probe(address)) }
        catch (e: kotlinx.coroutines.CancellationException) { throw e }
        catch (_: Exception) { null }
    }
}

internal fun lyricsPath(song: String) = "music/tracks/$song/lyrics"
