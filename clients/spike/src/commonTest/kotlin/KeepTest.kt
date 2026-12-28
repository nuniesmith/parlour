import kotlinx.coroutines.test.*
import kotlinx.serialization.json.*
import kotlin.test.*

@OptIn(kotlinx.coroutines.ExperimentalCoroutinesApi::class)
class KeepTest {
    /** A phone's folder. A fetch arrives when the test says so. */
    private class Folder : KeptFiles {
        val held = mutableMapOf<String, String>()
        val fetching = mutableMapOf<String, String>()
        val fetched = mutableListOf<String>()
        override fun folders() = held.keys.map { it.substringBefore('/') }.distinct()
        override fun read(path: String) = held[path]
        override fun write(path: String, text: String?): Boolean {
            if (text != null) held[path] = text else held.keys.removeAll { it == path || it.startsWith("$path/") }
            return true
        }
        override fun has(path: String) = path in held
        var metered = false
        var free = 1_000_000_000L
        val wifi = mutableMapOf<String, Boolean>()
        override fun metered() = metered
        override fun free() = free
        override fun fetch(path: String, url: String, sha256: String, wifi: Boolean) { if (path !in fetching) { this.wifi[path] = wifi; fetching[path] = url; fetched.add(sha256) } }
        override fun arrived(path: String) = if (path in fetching) 40L else -1
        override fun cancel(folder: String) { fetching.keys.removeAll { it.startsWith(folder) } }
        override fun whenReady(done: () -> Unit) = done()
        fun arrive(sha: String) { val path = fetching.keys.first { sha in it }; fetching.remove(path); held[path] = "sound" }
        fun fail() = fetching.clear()
    }

    private class Rig(val test: TestScope) {
        val folder = Folder()
        var reachable = true
        /** What the server answers with instead. */
        var trouble: Exception? = null
        var offline = false
        var slow = 0L
        var refused = false
        var manifest = manifest("v1", "aa", "bb")
        var place = 10_000L
        var length = 120_000L
        /** The profile the server has this sign-in on. */
        var active = "me"
        var film = film("m1")
        var captions = { "WEBVTT" }
        var watched = 0L to false
        /** The file of the edition last played, once the film has several. */
        var last: String? = null
        var next = "[]"
        var replies = mutableListOf<String>()
        val sent = mutableListOf<Pair<String, JsonObject>>()
        val owner = Owner("srv", "me", "Jo", false, "https://h")
        lateinit var keep: Keep
        var api = phone(null)
        private fun phone(token: String?) = Phone(token = token) { method, path, body, by -> keep.answer(method, path, if (offline) null else ({ server(by?.profile, method, path, body) })) }.of("me")
        init { open() }
        fun open() { keep = Keep(api, folder, owner, "https://h", test.backgroundScope, plays = { """{"caps":"PLAYS"}""" }, now = { NOW + test.currentTime }) }
        /** The app starts again without a server, so nobody signs in. */
        fun restartOffline() { offline = true; api = phone("offline"); open() }
        suspend fun signIn() = api.restore("""{"token":"fixture","identity":{"server_id":"srv"}}""")

        private suspend fun server(profile: String?, method: String, path: String, body: String?): String {
            if (slow > 0) kotlinx.coroutines.delay(slow)
            if (!reachable) throw Unreachable()
            trouble?.let { throw it }
            if (profile != active) throw OtherProfile()
            if (body != null) sent.add("$method $path" to Json.parseToJsonElement(body).jsonObject)
            return when {
                path == "profiles" -> "[]"
                path.startsWith("items/f/download?client=ios") || path == "items/g/download?client=ios" -> film
                path == "items/f" -> """{"id":"f","title":"Harbour","kind":"movie","has_poster":true,"user_state":{"position_ms":${watched.first},"played":${watched.second},"is_favorite":true},
                    "editions":[${last?.let { l -> listOf("std" to "null", "cut" to "\"Final Cut\"").joinToString(",") { (id, name) -> """{"file_id":"$id","name":$name,"selected":${id == l}}""" } }.orEmpty()}]}"""
                path == "items/s/next-episodes" -> next
                path == "items/g" -> """{"id":"g","title":"Night","kind":"episode"}"""
                path.startsWith("subtitles/") -> captions()
                method == "POST" && "/download" in path -> { if (refused) throw TransportError("Turned off."); manifest = none("downloading"); "" }
                "/download" in path -> if (manifest == "gone") throw Gone() else manifest
                path == "podcast-episodes/b?client=ios" -> """{"id":"b","podcast_id":"s","show_title":"Calm","title":"Tides","downloaded":true,
                    "stream_url":"/api/v1/one","delivery":"file","progress":{"position_ms":0,"finished":false}}"""
                path == "music/albums/al?client=ios" -> """{"id":"al","library_id":"m","title":"Tidewater Songs","artists":[],"has_cover":true,"track_count":2,"duration_ms":120000,"is_favorite":false,
                    "tracks":[${song("w")},${song("k")}]}"""
                path.startsWith("music/tracks/") -> """{"passages":[{"text":"Words of ${path.split('/')[2]}"}]}"""
                path.endsWith("/chapters") -> """{"chapters":[]}"""
                path == "audiobooks/b?client=ios" -> """{"id":"b","title":"Tides","authors":["Ann"],"duration_ms":$length,"has_cover":true,
                    "progress":{"position_ms":$place,"finished":false},"tracks":[{"start_ms":0,"stream_url":"/api/v1/one"}],
                    "chapters":[{"title":"A","start_ms":0,"end_ms":120000}]}"""
                path.endsWith("/bookmarks") -> "[]"
                "artwork" in path -> "picture"
                path == "sync/progress" && replies.isEmpty() -> {
                    place = Json.parseToJsonElement(body!!).jsonObject["progress"]!!.jsonArray.last().jsonObject["position_ms"]!!.jsonPrimitive.long
                    """{"results":[{"status":"applied"}]}"""
                }
                path == "sync/progress" -> """{"results":[${replies.removeFirst()}]}"""
                method == "PUT" -> """{"position_ms":${Json.parseToJsonElement(body!!).jsonObject["position_ms"]},"finished":false}"""
                path == "listening/sessions" -> """{"results":[]}"""
                else -> """{"session_id":"s"}"""
            }
        }
        fun after(ms: Long) { test.advanceTimeBy(ms); test.runCurrent() }
        fun bodies(call: String) = sent.filter { it.first == call }.map { it.second }
        fun item() = keep.find("b")!!
        fun downloaded() { keep.download("b", false, "Tides", "Ann"); after(1); folder.arrive("aa"); folder.arrive("bb"); after(1000) }
        fun keepFilm(id: String = "f") { keep.download(id, false, "Harbour", "", video = true); after(1); folder.arrive("mm"); after(1000) }
        suspend fun play(output: BookPlayerTest.Output): BookPlayer {
            val book = api.book("b")
            return BookPlayer(api, keep.local(book) ?: book, "https://h", output, test.backgroundScope, clock = { test.currentTime }, keep = keep)
        }
    }

    @Test fun aBookIsWholeOnlyWhenEveryFileArrived() = runTest {
        val rig = Rig(this); rig.signIn()
        rig.keep.download("b", false, "Tides", "Ann"); rig.after(1)
        assertEquals("https://h/api/v1/stream/bb", rig.folder.fetching.values.last())
        rig.folder.arrive("aa"); rig.after(1000)
        assertNull(rig.item().copy)
        assertEquals("Downloading 70% of 1 kB", rig.keep.line(rig.item()))
        assertNull(rig.keep.local(rig.api.book("b")), "half a book streams")
        rig.folder.arrive("bb"); rig.after(1000)
        val local = rig.keep.local(rig.api.book("b"))!!
        assertEquals(listOf("srv-me/b/aa.mp3" to 0L, "srv-me/b/bb.mp3" to 60_000L), local.tracks!!.map { it.streamUrl to it.startMs })
        assertEquals(1, rig.folder.owners().size)
    }

    @Test fun anAlbumPlaysFromTheDeviceSongBySong() = runTest {
        val rig = Rig(this); rig.signIn()
        rig.manifest = """{"downloadable":true,"version":"v1","files":[${listOf("w" to "aa", "k" to "bb").joinToString(",") { (id, sha) ->
            """{"file_id":"f$id","item_id":"$id","name":"$id.flac","start_ms":0,"size_bytes":100,"sha256":"$sha","url":"/api/v1/stream/$sha"}""" }}]}"""
        rig.keep.download("al", false, "Tidewater Songs", "Mara Finch", album = true); rig.after(1)
        val songs = rig.api.album("al").tracks!!
        rig.folder.arrive("aa"); rig.after(1000)
        assertNull(rig.keep.song(songs[0]), "half an album streams")
        rig.folder.arrive("bb"); rig.after(1000)
        rig.restartOffline()
        val kept = rig.api.album("al").tracks!!
        assertEquals("picture", rig.api.poster("al"))
        assertEquals(listOf("Words of k"), rig.api.lyrics("k").map { it.text })
        val output = BookPlayerTest.Output { testScheduler.currentTime }
        val player = MusicPlayer(rig.api, "https://h", output, backgroundScope, clock = { testScheduler.currentTime }, local = { rig.keep.song(it) })
        player.play(kept, 1)
        assertEquals("srv-me/al/bb.flac @0", output.loads.single(), "at once, without asking for an address")
        assertTrue(player.playsFrom("al"))
        player.play(listOf(kept[0].copy(id = "new")))
        assertFalse(player.playsFrom("al"), "a song added since isn't here")
    }

    @Test fun aFailedTransferAsksAgainThenGivesUp() = runTest {
        val rig = Rig(this); rig.signIn()
        rig.keep.download("b", false, "Tides", "Ann"); rig.after(1)
        rig.folder.arrive("aa"); rig.folder.fail(); rig.after(2000)
        assertEquals(listOf("aa", "bb", "bb"), rig.folder.fetched, "only what is missing")
        rig.folder.fail(); rig.after(2000); rig.folder.fail(); rig.after(2000)
        assertFalse(rig.item().wanted)
        assertTrue(rig.keep.line(rig.item()).startsWith("Could not download"))
        rig.keep.download("b", false, "Tides", "Ann"); rig.after(1); rig.folder.arrive("bb"); rig.after(1000)
        assertNotNull(rig.item().copy)
    }

    @Test fun theServerFetchesAnEpisodeItOnlyStreams() = runTest {
        val rig = Rig(this); rig.signIn()
        rig.manifest = none("not_downloaded")
        rig.keep.download("b", true, "Tides", "Calm"); rig.after(1)
        assertEquals("The server is getting this episode first", rig.keep.line(rig.item()))
        rig.after(20_000)
        assertEquals(1, rig.bodies("POST podcast-episodes/b/download").size, "asked once, then waited for")
        rig.manifest = manifest("v1", "aa"); rig.after(5000)
        rig.folder.arrive("aa"); rig.after(1000)
        assertNotNull(rig.item().copy)
    }

    @Test fun anEpisodeTheServerCannotGetStops() = runTest {
        val rig = Rig(this); rig.signIn()
        rig.manifest = none("not_downloaded")
        rig.keep.download("b", true, "Tides", "Calm"); rig.after(1)
        rig.manifest = none("not_downloaded"); rig.after(5000)
        assertFalse(rig.item().wanted)
        assertTrue("could not get this episode" in rig.keep.line(rig.item()))
        // Trying again asks the server again, which may now refuse.
        rig.refused = true
        rig.keep.download("b", true, "Tides", "Calm"); rig.after(1)
        assertEquals("Turned off.", rig.keep.line(rig.item()))
        assertEquals(2, rig.bodies("POST podcast-episodes/b/download").size)
    }

    @Test fun anUnfinishedDownloadGoesOnAfterARestartAndWithoutAServer() = runTest {
        val rig = Rig(this); rig.signIn()
        rig.keep.download("b", false, "Tides", "Ann"); rig.after(1)
        // iOS finishes the files while the app is gone.
        rig.folder.arrive("aa"); rig.folder.arrive("bb")
        rig.reachable = false; rig.open(); rig.after(1)
        assertNotNull(rig.item().copy)
    }

    @Test fun aClosedOneWritesNothingOverTheNext() = runTest {
        val rig = Rig(this); rig.signIn()
        rig.keep.download("b", false, "Tides", "Ann"); rig.after(1)
        rig.keep.close(); rig.open(); rig.after(1)
        rig.keep.remove("b"); rig.after(60_000)
        assertFalse(rig.folder.held.keys.any { it.startsWith("srv-me/b/") }, "the first one would fetch it again")
        assertEquals(listOf("aa", "bb"), rig.folder.fetched)
        rig.open()
        assertNull(rig.keep.find("b"))
    }

    @Test fun anUpdateKeepsTheOldFilesUntilTheNewOnesAreHere() = runTest {
        val rig = Rig(this); rig.signIn(); rig.downloaded()
        rig.manifest = manifest("v2", "aa", "cc")
        rig.keep.check()
        assertTrue(rig.keep.hasNewer("b"))
        rig.keep.download("b", false, "Tides", "Ann"); rig.after(1)
        assertEquals("cc", rig.folder.fetched.last(), "an unchanged file isn't fetched again")
        assertEquals("srv-me/b/bb.mp3", rig.keep.local(rig.api.book("b"))!!.tracks!!.last().streamUrl)
        rig.folder.arrive("cc"); rig.after(1000)
        assertEquals("srv-me/b/cc.mp3", rig.keep.local(rig.api.book("b"))!!.tracks!!.last().streamUrl)
        assertFalse(rig.folder.held.keys.any { "/bb." in it })
        assertFalse(rig.keep.hasNewer("b"))
        rig.offline = true
        assertEquals("Tides", rig.api.book("b").title, "its page moved to the new version")
    }

    @Test fun aBookPlaysOnThroughAnUpdate() = runTest {
        val rig = Rig(this); rig.signIn(); rig.downloaded()
        val output = BookPlayerTest.Output { currentTime }
        val player = rig.play(output)
        player.play(); rig.after(5000)
        // Cut into other files, which start at 0, 20 and 50 s.
        rig.manifest = manifest("v2", "cc", "dd", "ee").replace(":60000", ":20000").replace(":120000", ":50000")
        rig.keep.download("b", false, "Tides", "Ann"); rig.after(1)
        listOf("cc", "dd", "ee").forEach(rig.folder::arrive); rig.after(1000)
        // The phone has let go of the file that played.
        output.events!!.failed(); rig.after(1)
        assertEquals("srv-me/b/cc.mp3 @${player.position}", output.loads.last())
        output.pause(); output.events!!.ended(); rig.after(1)
        assertEquals("srv-me/b/dd.mp3 @0", output.loads.last())
        assertTrue(player.playing); assertNull(player.error)
        // Its first files again, and the end of one that isn't there any more.
        rig.manifest = manifest("v3", "aa", "bb")
        rig.keep.download("b", false, "Tides", "Ann"); rig.after(1)
        listOf("aa", "bb").forEach(rig.folder::arrive); rig.after(1000)
        output.pause(); output.events!!.ended(); rig.after(1)
        assertEquals("srv-me/b/aa.mp3 @50000", output.loads.last(), "by its place in the book")
        rig.keep.remove("b")
        output.pause(); output.events!!.ended(); rig.after(1)
        assertEquals("https://h/api/v1/one @60000", output.loads.last(), "it streams on")
    }

    @Test fun cancellingAnUpdateKeepsWhatWasThere() = runTest {
        val rig = Rig(this); rig.signIn(); rig.downloaded()
        rig.manifest = manifest("v2", "aa", "cc")
        rig.keep.download("b", false, "Tides", "Ann"); rig.after(1)
        rig.keep.cancel("b"); rig.after(1000)
        assertTrue(rig.folder.held.keys.containsAll(listOf("srv-me/b/aa.mp3", "srv-me/b/bb.mp3")))
        rig.offline = true
        assertEquals("Tides", rig.api.book("b").title)
    }

    @Test fun whatTheProfileCanNoLongerReachIsRemoved() = runTest {
        val rig = Rig(this); rig.signIn(); rig.downloaded()
        rig.reachable = false
        assertFailsWith<Unreachable> { rig.keep.check() }
        assertNotNull(rig.item().copy)
        rig.reachable = true; rig.manifest = "gone"; rig.keep.check()
        assertNull(rig.keep.find("b"))
        assertFalse(rig.folder.held.keys.any { it.startsWith("srv-me/b/") })
    }

    @Test fun anotherProfileNeitherLosesNorTakesWhatIsKept() = runTest {
        val rig = Rig(this); rig.signIn(); rig.downloaded()
        rig.keep.at("b", false, 20_000, false)
        rig.sent.clear()
        // The server took the choice of another one, who can't reach the book. Its answer was lost.
        rig.active = "mia"; rig.manifest = "gone"
        assertFailsWith<OtherProfile> { rig.keep.check() }
        assertFailsWith<OtherProfile> { rig.keep.push() }
        assertNotNull(rig.item().copy, "it was dropped for them")
        assertTrue(rig.sent.isEmpty(), "its place was saved as theirs")
        rig.active = "me"; rig.keep.push()
        assertEquals(1, rig.bodies("POST sync/progress").size, "sent once its own profile is back")
    }

    @Test fun aServerThatNeverAnswersHoldsUpNoPlace() = runTest {
        val rig = Rig(this); rig.length = 5 * 3_600_000L; rig.signIn(); rig.downloaded()
        // A network, but no way to the server: every request takes 20 s to fail.
        rig.slow = 20_000; rig.reachable = false
        val player = rig.play(BookPlayerTest.Output { currentTime })
        player.play(); rig.after(3_600_000)
        rig.offline = true
        assertTrue(player.position - rig.api.book("b").progress!!.positionMs <= 15_000, "written down as it is reached")
        rig.offline = false
        player.pause(); val paused = NOW + currentTime
        // In the morning the server is back, and somebody else was further on in the night.
        rig.after(8 * 3_600_000L); rig.slow = 0; rig.reachable = true; rig.sent.clear()
        player.close(); rig.after(1); rig.keep.push()
        val place = rig.bodies("POST sync/progress").single()["progress"]!!.jsonArray.single().jsonObject
        assertEquals(listOf("${player.position}", isoTime(paused)), listOf("position_ms", "client_updated_at").map { place[it]!!.jsonPrimitive.content })
        assertTrue(rig.bodies("PUT audiobooks/b/progress").isEmpty(), "not as if it was reached just now")
    }

    @Test fun aSlowAnswerDoesNotStandInForANewerPlace() = runTest {
        val rig = Rig(this); rig.signIn(); rig.downloaded()
        val player = rig.play(BookPlayerTest.Output { currentTime })
        player.play(); rig.after(14_000)
        rig.slow = 20_000; rig.after(20_000)
        // The first answer comes after the second place was reached. Then the server is gone.
        rig.reachable = false; rig.after(3_000)
        rig.offline = true
        assertEquals(40_000, rig.api.book("b").progress!!.positionMs)
    }

    @Test fun whatWasHeardAwayIsSentBeforeItsPageOpens() = runTest {
        val rig = Rig(this); rig.signIn(); rig.downloaded()
        rig.keep.at("b", false, 90_000, false)
        assertEquals(90_000, rig.api.book("b").progress!!.positionMs)
        // One that isn't kept, too.
        rig.keep.at("c", false, 70_000, false); rig.sent.clear()
        assertFails { rig.api.book("c") }
        assertEquals(1, rig.bodies("POST sync/progress").size)
    }

    @Test fun aSlowServerIsNotWaitedForWhenThePageIsHere() = runTest {
        val rig = Rig(this); rig.signIn(); rig.downloaded()
        rig.slow = 20_000
        val before = currentTime
        assertEquals("Tides", rig.api.book("b").title)
        assertEquals(5000, currentTime - before)
        assertEquals("picture", rig.api.poster("b"))
        assertFailsWith<Unreachable> { rig.reachable = false; rig.api.book("other") }
    }

    @Test fun aServerInTroubleIsLikeNone() = runTest {
        val rig = Rig(this); rig.signIn(); rig.downloaded()
        // iOS says what is wrong in words, Android with an exception of its own.
        for (trouble in listOf(TransportError("Check your username, password or profile PIN."), IllegalStateException("500"))) {
            rig.keep.at("b", false, 20_000, false)
            rig.trouble = trouble
            assertEquals(20_000, rig.api.book("b").progress!!.positionMs)
            assertEquals("picture", rig.api.poster("b"))
            val player = rig.play(BookPlayerTest.Output { currentTime })
            player.play(); rig.after(20_000)
            assertTrue(player.playing && player.away); assertNull(player.error)
            rig.trouble = null; rig.sent.clear(); rig.after(15_000)
            assertFalse(player.away)
            assertEquals("50000", rig.bodies("POST sync/progress").last()["progress"]!!.jsonArray.single().jsonObject["position_ms"]!!.jsonPrimitive.content)
            player.close(); rig.after(1)
        }
        rig.trouble = Gone()
        assertFailsWith<Gone> { rig.api.book("b") }
    }

    @Test fun listeningOfflineKeepsThePlaceAndSendsItOnce() = runTest {
        val rig = Rig(this); rig.signIn(); rig.downloaded()
        rig.offline = true; rig.sent.clear()
        val output = BookPlayerTest.Output { currentTime }
        val player = rig.play(output)
        player.play(); rig.after(20_000)
        assertEquals("srv-me/b/aa.mp3 @10000", output.loads.single())
        assertTrue(player.away); assertNull(player.error)
        player.pause(); rig.after(1); player.close(); rig.after(1)
        rig.restartOffline()
        assertEquals(30_000, rig.api.book("b").progress!!.positionMs, "reopened offline")

        // The app starts again, with a server.
        rig.offline = false; rig.open(); rig.keep.push()
        val place = rig.bodies("POST sync/progress").single()["progress"]!!.jsonArray.single().jsonObject
        assertEquals("30000", place["position_ms"]!!.jsonPrimitive.content)
        assertEquals("b", place["item_id"]!!.jsonPrimitive.content)
        val listen = rig.bodies("POST listening/sessions").single()["sessions"]!!.jsonArray.single().jsonObject
        assertEquals(listOf("10000", "30000", "20000"), listOf("start_position_ms", "position_ms", "listened_ms").map { listen[it]!!.jsonPrimitive.content })
        assertTrue(rig.bodies("PUT audiobooks/b/progress").isEmpty(), "never the online write")
        rig.sent.clear(); rig.keep.push()
        assertTrue(rig.sent.isEmpty(), "sent once")
    }

    @Test fun losingTheServerMidwaySplitsTheListen() = runTest {
        val rig = Rig(this); rig.signIn(); rig.downloaded(); rig.sent.clear()
        val output = BookPlayerTest.Output { currentTime }
        val player = rig.play(output)
        player.play(); rig.after(20_000)
        rig.reachable = false; rig.after(30_000)
        assertTrue(player.playing && player.away)
        rig.reachable = true; rig.after(15_000)
        assertFalse(player.away)
        val live = rig.bodies("POST playback/progress").sumOf { it["listened_ms"]!!.jsonPrimitive.long }
        val away = rig.bodies("POST listening/sessions").flatMap { it["sessions"]!!.jsonArray }.sumOf { it.jsonObject["listened_ms"]!!.jsonPrimitive.long }
        player.close(); rig.after(1)
        val all = rig.bodies("POST playback/stopped").sumOf { it["listened_ms"]!!.jsonPrimitive.long } + live + away
        assertTrue(all in 64_900..65_100, "nothing lost or counted twice: $live + $away, $all")
        assertEquals(2, rig.bodies("POST playback/start").size)
    }

    @Test fun aNewerPlaceFromAnotherDeviceWins() = runTest {
        val rig = Rig(this); rig.signIn(); rig.downloaded()
        rig.keep.at("b", false, 20_000, false)
        rig.replies.add("""{"status":"stale","progress":{"position_ms":90000,"finished":false}}""")
        rig.keep.push()
        rig.offline = true
        assertEquals(90_000, rig.api.book("b").progress!!.positionMs)
    }

    @Test fun aFailedSendKeepsEverything() = runTest {
        val rig = Rig(this); rig.signIn(); rig.downloaded()
        rig.keep.at("b", false, 20_000, true)
        rig.reachable = false
        assertFailsWith<Unreachable> { rig.keep.push() }
        rig.open(); rig.reachable = true; rig.sent.clear(); rig.keep.push()
        assertEquals("true", rig.bodies("POST sync/progress").single()["progress"]!!.jsonArray.single().jsonObject["finished"]!!.jsonPrimitive.content)
    }

    @Test fun startingOverOnlineIsRememberedOffline() = runTest {
        val rig = Rig(this); rig.signIn(); rig.downloaded()
        rig.api.startOver("b")
        rig.offline = true
        assertEquals(0, rig.api.book("b").progress!!.positionMs)
    }

    @Test fun aFilmWaitsForWifiUnlessTold() = runTest {
        val rig = Rig(this); rig.signIn()
        rig.folder.metered = true
        rig.keep.download("f", false, "Harbour", "", video = true); rig.after(1)
        assertEquals("Waiting for Wi-Fi · 1 kB", rig.keep.line(rig.keep.find("f")!!))
        assertEquals(listOf(true), rig.folder.wifi.values.toList())
        rig.keep.anyway("f"); rig.after(1)
        assertEquals(listOf(false), rig.folder.wifi.values.toList())
        assertFalse(rig.keep.waitsForWifi("f"))
        rig.folder.arrive("mm"); rig.after(1000)
        assertNotNull(rig.keep.find("f")!!.copy)
        // A book uses any connection.
        rig.keep.download("b", false, "Tides", "Ann"); rig.after(1)
        assertFalse(rig.folder.wifi.getValue("srv-me/b/aa.mp3"))
    }

    @Test fun aKeptEditionHasItsOwnFileAndPlace() = runTest {
        val rig = Rig(this); rig.signIn()
        rig.last = "std"; rig.watched = 20_000L to false
        val film = rig.api.detail("f")
        assertEquals("std", film.edition(null, rig.keep, false)!!.fileId, "the one last played")
        val cut = film.edition("cut", rig.keep, false)!!
        rig.keep.download("f", false, "Harbour", "", video = true, edition = cut); rig.after(1); rig.folder.arrive("mm"); rig.after(1000)
        assertEquals("POST items/f/download?client=ios&file_id=cut", rig.sent.first { "/download" in it.first }.first)
        assertEquals("Final Cut · On this device · 1 kB", rig.keep.line(rig.keep.find("f")!!))
        assertEquals("cut", rig.api.detail("f").edition(null, rig.keep, false)!!.fileId, "the one that is here")
        assertNull(rig.keep.plan("f", "std"), "the other one streams")
        assertEquals(0, rig.keep.plan("f", "cut")!!.resumePositionMs, "the saved place is in the other one")
        rig.restartOffline()
        assertNull(rig.api.detail("f").edition(null, rig.keep, true), "no choice without the server")
        PlaybackReports(rig.api, rig.keep.plan("f")!!, rig.keep).event(30_000, false)
        rig.offline = false; rig.open(); rig.keep.push()
        val place = rig.bodies("POST sync/progress").single()["progress"]!!.jsonArray.single().jsonObject
        assertEquals("ff", place["file_id"]!!.jsonPrimitive.content)
        rig.last = "cut"; rig.watched = 40_000L to false
        rig.api.detail("f")
        assertEquals(40_000, rig.keep.plan("f")!!.resumePositionMs)
    }

    @Test fun aFilmIsAskedForAgainOnlyWhileItIsMade() = runTest {
        val rig = Rig(this); rig.signIn()
        fun asked() = rig.sent.count { "items/f/download" in it.first }
        val ready = rig.film
        rig.film = none("converting")
        rig.keep.download("f", false, "Harbour", "", video = true); rig.after(1)
        assertEquals("The server is preparing this. You can close Parlour and open it again later.", rig.keep.line(rig.keep.find("f")!!))
        assertEquals("PLAYS", rig.sent.first { "items/f/download" in it.first }.second["caps"]!!.jsonPrimitive.content)
        rig.film = ready; rig.after(5000)
        rig.folder.arrive("mm"); rig.after(1000)
        val before = asked()
        rig.keep.check()
        assertEquals(before, asked(), "looking for changes would start another copy")
    }

    @Test fun aFilmThatNeedsConvertingLeavesTheListAndSaysWhy() = runTest {
        val rig = Rig(this); rig.signIn()
        rig.film = none("needs_conversion")
        rig.keep.download("f", false, "Harbour", "", video = true); rig.after(1)
        assertNull(rig.keep.find("f"))
        assertEquals("This server can't convert this video for a phone.", rig.keep.note("f"))
    }

    @Test fun aFilmComesWithItsCaptionsOrSaysSo() = runTest {
        val rig = Rig(this); rig.signIn()
        fun film() = rig.keep.find("f")!!
        rig.captions = { throw Unreachable() }
        rig.keep.download("f", false, "Harbour", "", video = true); rig.after(1)
        assertEquals("Waiting for the server", rig.keep.line(film()))
        rig.captions = { "WEBVTT" }; rig.after(15_000)
        rig.folder.arrive("mm"); rig.after(1000)
        assertEquals("WEBVTT", rig.folder.read(rig.keep.plan("f")!!.subtitles.single().url!!))
        assertFalse(rig.keep.lacksCaptions(film()))
        rig.keep.remove("f")
        rig.captions = { throw TransportError("The server returned 500.") }
        rig.keepFilm()
        assertTrue(rig.keep.plan("f")!!.subtitles.isEmpty(), "the film is kept without them")
        assertTrue(rig.keep.lacksCaptions(film()))
    }

    @Test fun aFullDeviceFetchesNothing() = runTest {
        val rig = Rig(this); rig.signIn()
        rig.folder.free = 200_000_050
        rig.keep.download("f", false, "Harbour", "", video = true); rig.after(1)
        assertTrue(rig.folder.fetched.isEmpty())
        assertTrue(rig.keep.line(rig.keep.find("f")!!).startsWith("Not enough space"))
    }

    @Test fun aKeptFilmPlaysWithoutTheServerAndSendsItsPlace() = runTest {
        val rig = Rig(this); rig.signIn()
        rig.watched = 20_000L to false
        rig.keepFilm()
        rig.restartOffline()
        val plan = rig.keep.plan("f")!!
        assertEquals("srv-me/f/mm.mkv", plan.streamUrl)
        assertEquals(20_000, plan.resumePositionMs)
        assertEquals(1, plan.audioStreamIndex)
        assertEquals("WEBVTT", rig.folder.read(plan.subtitles.single().url!!), "the track without a file is left out")
        assertNull(plan.nextEpisode, "the next episode isn't here")
        val stopped = PlaybackReports(rig.api, plan, rig.keep)
        assertFalse(stopped.event(0, stopped = true))
        assertEquals(20_000, rig.keep.plan("f")!!.resumePositionMs, "leaving before it plays moves nothing")
        val reports = PlaybackReports(rig.api, plan, rig.keep)
        reports.event(30_000, false); reports.event(50_000, true)
        assertEquals(50_000, rig.api.detail("f").userState!!.positionMs)
        assertTrue(rig.api.detail("f").userState!!.isFavorite)
        rig.offline = false; rig.open(); rig.sent.clear(); rig.keep.push()
        val place = rig.bodies("POST sync/progress").single()["progress"]!!.jsonArray.single().jsonObject
        assertEquals(listOf("f", "50000"), listOf("item_id", "position_ms").map { place[it]!!.jsonPrimitive.content })
        assertNull(place["finished"])
    }

    @Test fun aKeptFilmReportsWhileTheServerIsThere() = runTest {
        val rig = Rig(this); rig.signIn(); rig.keepFilm(); rig.sent.clear()
        val reports = PlaybackReports(rig.api, rig.keep.plan("f")!!, rig.keep)
        reports.event(1000, false); reports.event(11_000, false)
        rig.reachable = false
        assertFalse(reports.event(90_000, false), "it plays on")
        rig.reachable = true
        reports.event(95_000, true)
        assertEquals(1, rig.bodies("POST playback/start").size, "one play")
        rig.keep.push()
        assertTrue(rig.bodies("POST sync/progress").isEmpty(), "the server has the last place")
        rig.offline = true
        val seen = rig.api.detail("f").userState!!
        assertTrue(seen.played, "95 of 100 seconds counts as watched")
        assertEquals(0L to 0L, seen.positionMs to rig.keep.plan("f")!!.resumePositionMs)
    }

    @Test fun aSecondViewingOfAKeptFilmGoesOnWhereItStopped() = runTest {
        val rig = Rig(this); rig.signIn()
        rig.watched = 0L to true
        rig.keepFilm()
        rig.restartOffline()
        PlaybackReports(rig.api, rig.keep.plan("f")!!, rig.keep).event(40_000, false)
        val state = rig.api.detail("f").userState!!
        assertEquals(Triple(true, 40_000L, 40_000L), Triple(state.played, state.positionMs, rig.keep.plan("f")!!.resumePositionMs))
    }

    @Test fun aSlowAnswerDoesNotMakeAnotherViewing() = runTest {
        val rig = Rig(this); rig.signIn(); rig.keepFilm(); rig.sent.clear()
        rig.slow = 8_000
        val reports = PlaybackReports(rig.api, rig.keep.plan("f")!!, rig.keep)
        reports.event(1000, false); rig.slow = 100
        // This one waits for the answer to the first, and then says its own place.
        for (at in listOf(11_000L, 21_000L)) reports.event(at, false)
        reports.event(40_000, true)
        assertEquals(1, rig.bodies("POST playback/start").size)
        assertEquals(listOf("11000", "21000"), rig.bodies("POST playback/progress").map { it["position_ms"]!!.jsonPrimitive.content })
        assertEquals(listOf("s", "40000"), rig.bodies("POST playback/stopped").single().let { listOf(it["session_id"], it["position_ms"]) }.map { it!!.jsonPrimitive.content })
        rig.keep.push()
        assertTrue(rig.bodies("POST sync/progress").isEmpty(), "the server has the last place")
        // One that is never answered is given up, and the next report starts it.
        rig.slow = 0; rig.reachable = false; rig.sent.clear()
        val again = PlaybackReports(rig.api, rig.keep.plan("f")!!, rig.keep)
        again.event(1000, false); rig.reachable = true; again.event(11_000, false)
        assertEquals(listOf("11000"), rig.bodies("POST playback/start").map { it["position_ms"]!!.jsonPrimitive.content })
    }

    @Test fun aKeptFilmClosedHoursLaterMovesNothing() = runTest {
        val rig = Rig(this); rig.signIn(); rig.keepFilm()
        val reports = PlaybackReports(rig.api, rig.keep.plan("f")!!, rig.keep)
        reports.event(1000, false)
        rig.reachable = false; reports.event(30_000, false); val paused = NOW + currentTime
        rig.after(8 * 3_600_000L); rig.reachable = true; rig.sent.clear()
        reports.event(30_000, false); reports.event(30_000, true)
        assertEquals(listOf(JsonPrimitive(false)), rig.sent.map { it.second["moved"] }.distinct(), "another device may have moved on: ${rig.sent}")
        rig.keep.push()
        val place = rig.bodies("POST sync/progress").single()["progress"]!!.jsonArray.single().jsonObject
        assertEquals(listOf("30000", isoTime(paused)), listOf("position_ms", "client_updated_at").map { place[it]!!.jsonPrimitive.content })
    }

    @Test fun theNextEpisodeFollowsOnlyWhenItIsHere() = runTest {
        val rig = Rig(this); rig.signIn(); rig.keepFilm()
        assertNull(rig.keep.plan("f")!!.nextEpisode)
        rig.keepFilm("g")
        rig.restartOffline()
        val reports = PlaybackReports(rig.api, rig.keep.plan("f")!!, rig.keep)
        reports.event(1000, false)
        assertEquals("srv-me/g/mm.mkv", reports.next(100_000).streamUrl)
        reports.event(2000, false)
        assertEquals(2000, rig.keep.plan("g")!!.resumePositionMs)
    }

    @Test fun theNextEpisodesAreKeptInOrderAndOnlyOnce() = runTest {
        val rig = Rig(this); rig.signIn(); rig.keepFilm("g")
        val show = parlour.api.Video(id = "s", title = "Lantern Bay", kind = "series")
        rig.next = """[{"id":"g","title":"Night","kind":"episode","season_number":1,"episode_number":9},{"id":"f","title":"Harbour","kind":"episode","season_number":2,"episode_number":1}]"""
        // Watched while away: the server must know before it says what is next.
        rig.keep.at("g", false, 50_000, false)
        rig.sent.clear(); rig.folder.fetched.clear()
        rig.keep.downloadNext(show); rig.after(1)
        assertEquals(listOf("POST sync/progress", "POST items/f/download?client=ios"), rig.sent.map { it.first }, "the kept one isn't fetched again")
        assertEquals(listOf("g", "f"), rig.keep.chosen["s"]!!.map { it.id })
        val kept = rig.keep.find("f")!!
        assertEquals(listOf("S2:E1 · Harbour", "Lantern Bay · Season 2"), listOf(kept.title, kept.by))
        assertTrue(kept.video && rig.folder.wifi.values.last(), "it waits for Wi-Fi")
        rig.next = "[]"; rig.keep.downloadNext(show); rig.after(1)
        assertEquals("No unwatched episodes left to download.", rig.keep.note("s"))
        assertTrue(rig.keep.chosen["s"]!!.isEmpty())
        rig.reachable = false; rig.keep.downloadNext(show); rig.after(1)
        assertTrue(rig.keep.note("s")!!.startsWith("Could not reach Parlour"))
    }

    @Test fun downloadsTogetherShareTheFreeSpace() = runTest {
        val rig = Rig(this); rig.signIn()
        // Each needs 100 bytes, so there is room for one.
        rig.folder.free = SPARE + 150
        rig.keep.download("f", false, "Harbour", "", video = true); rig.keep.download("g", false, "Night", "", video = true); rig.after(1)
        assertTrue(rig.keep.find("f")!!.wanted, "the first goes on")
        assertFalse(rig.keep.find("g")!!.wanted)
        assertTrue(rig.keep.note("g")!!.endsWith("is free beside the other downloads."), rig.keep.note("g"))
        rig.folder.arrive("mm"); rig.after(1000)
        rig.keep.download("g", false, "Night", "", video = true); rig.after(1)
        assertTrue(rig.keep.find("g")!!.wanted, "what has arrived is no longer counted")
    }

    @Test fun downloadsSavedByAnOlderAppStillOpen() {
        val folder = Folder()
        folder.held["srv-me/kept.json"] = """{"owner":{"server":"srv","viewer":"me","name":"Jo","hasPin":false,"address":"https://h"},
            "kept":[{"id":"b","episode":false,"title":"Tides","by":"Ann","copy":{"version":"v1","files":[{"name":"0.MP3","sha256":"aa","bytes":100,"startMs":0}]},"wanted":false}]}"""
        assertEquals("Jo", folder.owners().single().name)
        // Its page didn't name the show then; the list did.
        val old = Kept("e", false, "S2:E1 · Harbour", "Lantern Bay · Season 2", video = true)
        val page = parlour.api.Video(id = "e", title = "Harbour", kind = "episode", seasonNumber = 2)
        assertEquals("Lantern Bay", page.keptAs(old).seriesTitle)
        assertEquals("Its own name", page.copy(seriesTitle = "Its own name").keptAs(old).seriesTitle)
        assertEquals(null, page.keptAs(old.copy(by = "")).seriesTitle, "a film is in no show")
    }

    @Test fun aDamagedFileLocksNobodyOut() = runTest {
        val rig = Rig(this); rig.signIn(); rig.downloaded()
        rig.keep.at("b", false, 20_000, false)
        val (list, places) = listOf("srv-me/kept.json", "srv-me/heard.json").map { it to rig.folder.held.getValue(it) }
        rig.folder.held[places.first] = places.second.dropLast(5); rig.open()
        assertEquals("On this device · 1 kB", rig.keep.line(rig.item()), "the downloads don't go with the places")
        rig.folder.held[places.first] = places.second
        for (rest in listOf("", list.second.dropLast(5))) {
            rig.folder.held[list.first] = rest; rig.folder.held["srv-me/b/aa.mp3"] = "sound"
            rig.open()
            assertTrue(rig.keep.damaged && rig.keep.kept.isEmpty())
            assertEquals(setOf(places.first), rig.folder.held.keys, "nobody could play or remove the rest")
        }
        rig.sent.clear(); rig.keep.push()
        assertEquals(1, rig.bodies("POST sync/progress").size, "the place still goes out")
        rig.downloaded(); rig.open()
        assertNotNull(rig.item().copy); assertFalse(rig.keep.damaged)
    }

    @Test fun sizesReadNaturally() = assertEquals(listOf("1 kB", "312 MB", "1.0 GB", "1.3 GB"), listOf(100L, 312_400_000L, 1_000_000_000L, 1_250_000_000L).map(::size))

    private companion object {
        const val NOW = 1_798_000_000_000
        fun film(version: String) = """{"downloadable":true,"reason":null,"version":"$version","files":[{"file_id":"ff","name":"Harbour.mkv","start_ms":0,"duration_ms":100000,
            "size_bytes":100,"sha256":"mm","url":"/api/v1/stream/mm"}],"video":{"audio_stream_index":1,"subtitles":[{"id":"s1","language":"en","url":"/api/v1/subtitles/s1?token=x"},{"id":"s2","url":null}],
            "default_subtitle_id":"s1","picture_subtitles_left_out":1,"segments":[],"segment_skip":"button","next_episode":{"id":"g","title":"Night","kind":"episode"},"autoplay_next":true}}"""
        fun song(id: String) = """{"id":"$id","album_id":"al","album":"Tidewater Songs","title":"$id","artists":[],"has_cover":true,"is_favorite":false,"file_id":"f$id","duration_ms":60000,
            "stream_url":"/api/v1/$id/aac.m4a","plan":{"action":"Transcode"}}"""
        fun none(why: String) = """{"downloadable":false,"reason":"$why","version":null,"files":[]}"""
        fun manifest(version: String, vararg shas: String) = """{"downloadable":true,"reason":null,"version":"$version","files":[""" +
            shas.withIndex().joinToString(",") { (i, sha) -> """{"name":"$i.MP3","start_ms":${i * 60_000},"size_bytes":100,"sha256":"$sha","url":"/api/v1/stream/$sha"}""" } + "]}"
    }
}
