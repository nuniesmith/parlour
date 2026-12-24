import kotlinx.coroutines.test.*
import kotlinx.serialization.json.*
import parlour.api.Book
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
        override fun fetch(path: String, url: String, sha256: String) { if (path !in fetching) { fetching[path] = url; fetched.add(sha256) } }
        override fun arrived(path: String) = if (path in fetching) 40L else -1
        override fun cancel(folder: String) { fetching.keys.removeAll { it.startsWith(folder) } }
        override fun whenReady(done: () -> Unit) = done()
        fun arrive(sha: String) { val path = fetching.keys.first { sha in it }; fetching.remove(path); held[path] = "sound" }
        fun fail() = fetching.clear()
    }

    private class Rig(val test: TestScope) {
        val folder = Folder()
        var reachable = true
        var offline = false
        var slow = 0L
        var refused = false
        var manifest = manifest("v1", "aa", "bb")
        var place = 10_000L
        var replies = mutableListOf<String>()
        val sent = mutableListOf<Pair<String, JsonObject>>()
        val owner = Owner("srv", "me", "Jo", false, "https://h")
        lateinit var keep: Keep
        var api = phone(null)
        private fun phone(token: String?) = Phone(token = token) { method, path, body, _ -> keep.answer(method, path, if (offline) null else ({ server(method, path, body) })) }
        init { open() }
        fun open() { keep = Keep(api, folder, owner, "https://h", test.backgroundScope, now = { NOW + test.currentTime }) }
        /** The app starts again without a server, so nobody signs in. */
        fun restartOffline() { offline = true; api = phone("offline"); open() }
        suspend fun signIn() = api.restore("""{"token":"fixture","identity":{"server_id":"srv"}}""")

        private suspend fun server(method: String, path: String, body: String?): String {
            if (slow > 0) kotlinx.coroutines.delay(slow)
            if (!reachable) throw Unreachable()
            if (body != null) sent.add("$method $path" to Json.parseToJsonElement(body).jsonObject)
            return when {
                path == "profiles" -> "[]"
                method == "POST" && "/download" in path -> { if (refused) throw TransportError("Turned off."); manifest = none("downloading"); "" }
                "/download" in path -> if (manifest == "gone") throw Gone() else manifest
                path == "podcast-episodes/b?client=ios" -> """{"id":"b","podcast_id":"s","show_title":"Calm","title":"Tides","downloaded":true,
                    "stream_url":"/api/v1/one","delivery":"file","progress":{"position_ms":0,"finished":false}}"""
                path.endsWith("/chapters") -> """{"chapters":[]}"""
                path == "audiobooks/b?client=ios" -> """{"id":"b","title":"Tides","authors":["Ann"],"duration_ms":120000,"has_cover":true,
                    "progress":{"position_ms":$place,"finished":false},"tracks":[{"start_ms":0,"stream_url":"/api/v1/one"}],
                    "chapters":[{"title":"A","start_ms":0,"end_ms":120000}]}"""
                path.endsWith("/bookmarks") -> "[]"
                "artwork" in path -> "picture"
                path == "sync/progress" -> """{"results":[${replies.removeFirstOrNull() ?: """{"status":"applied"}"""}]}"""
                method == "PUT" -> """{"position_ms":${Json.parseToJsonElement(body!!).jsonObject["position_ms"]},"finished":false}"""
                path == "listening/sessions" -> """{"results":[]}"""
                else -> """{"session_id":"s"}"""
            }
        }
        fun after(ms: Long) { test.advanceTimeBy(ms); test.runCurrent() }
        fun bodies(call: String) = sent.filter { it.first == call }.map { it.second }
        fun item() = keep.find("b")!!
        fun downloaded() { keep.download("b", false, "Tides", "Ann"); after(1); folder.arrive("aa"); folder.arrive("bb"); after(1000) }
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

    @Test fun aSlowServerIsNotWaitedForWhenThePageIsHere() = runTest {
        val rig = Rig(this); rig.signIn(); rig.downloaded()
        rig.slow = 20_000
        val before = currentTime
        assertEquals("Tides", rig.api.book("b").title)
        assertEquals(5000, currentTime - before)
        assertEquals("picture", rig.api.poster("b"))
        assertFailsWith<Unreachable> { rig.reachable = false; rig.api.book("other") }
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

    @Test fun sizesReadNaturally() = assertEquals(listOf("1 kB", "312 MB", "1.0 GB", "1.3 GB"), listOf(100L, 312_400_000L, 1_000_000_000L, 1_250_000_000L).map(::size))

    private companion object {
        const val NOW = 1_798_000_000_000
        fun none(why: String) = """{"downloadable":false,"reason":"$why","version":null,"files":[]}"""
        fun manifest(version: String, vararg shas: String) = """{"downloadable":true,"reason":null,"version":"$version","files":[""" +
            shas.withIndex().joinToString(",") { (i, sha) -> """{"name":"$i.MP3","start_ms":${i * 60_000},"size_bytes":100,"sha256":"$sha","url":"/api/v1/stream/$sha"}""" } + "]}"
    }
}
