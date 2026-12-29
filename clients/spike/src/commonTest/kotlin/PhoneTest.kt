import kotlinx.coroutines.test.runTest
import kotlinx.serialization.json.*
import parlour.api.Video
import kotlin.test.*

class PhoneTest {
    @Test fun defaultToHttpsAndKeepExplicitSchemes() {
        assertEquals("https://parlour.7gram.xyz", phoneOrigin(" parlour.7gram.xyz/ "))
        assertEquals("https://host:8585", phoneOrigin("https://host:8585/"))
        assertEquals("http://host", phoneOrigin("http://host"))
    }

    @Test fun onlySkipChoiceForOneUnprotectedViewer() = runTest {
        val phone = Phone { _, _, _, _ ->
            """{"profiles":[{"id":"a","name":"admin","has_pin":false},{"id":"b","name":"Sam","has_pin":true}]}"""
        }
        val viewers = phone.signIn("admin", "sample")
        assertNull(viewers.automaticViewer())
        assertNull(viewers.takeLast(1).automaticViewer())
        assertEquals("a", viewers.take(1).automaticViewer()?.id)
    }

    @Test fun profileSelectionPrecedesAuthenticatedHome() = runTest {
        val phone = Phone { _, path, body, by ->
            if (path == "items/v/artwork/poster?v=w300") {
                assertNull(body)
                assertEquals("fixture", by?.token)
                "YXJ0"
            } else if (path == "home") {
                assertNull(body)
                assertEquals("fixture", by?.token)
                """{"recently_added":[{"id":"v","kind":"movie","title":"Harbour"}],"extra":true}"""
            } else {
                assertEquals("auth/devices/sign-in", path)
                assertNull(by)
                val request = Json.parseToJsonElement(requireNotNull(body)).jsonObject
                if ("profile_id" !in request) {
                    assertFalse("pin" in request)
                    """{"profiles":[{"id":"p","name":"Alex","has_pin":true}]}"""
                } else {
                    assertEquals("p", request["profile_id"]?.jsonPrimitive?.content)
                    assertEquals("0123", request["pin"]?.jsonPrimitive?.content)
                    """{"token":"fixture"}"""
                }
            }
        }
        val viewer = phone.signIn("alex", "sample").single()
        assertFailsWith<IllegalStateException> { phone.home() }
        phone.signIn("alex", "sample", viewer, "0123")
        assertEquals("Harbour", phone.home().recentlyAdded?.single()?.title)
        assertEquals("YXJ0", phone.poster("v"))
    }

    @Test fun savedServerResumesAndReportsHls() = runTest {
        val record = """{"identity":{"server_id":"abc"},"addresses":{"lan":"https://lan"},"token":"fixture"}"""
        val probes = mutableListOf<String>()
        assertEquals("https://origin", resolvePhone("https://origin", record) {
            probes.add(it)
            if (it.endsWith("lan")) """{"server_id":"wrong"}""" else """{"server_id":"abc"}"""
        })
        assertEquals(listOf("https://lan", "https://origin"), probes)
        val events = mutableListOf<Pair<String, Long>>()
        val phone = Phone { _, path, body, by ->
            assertEquals("fixture", by?.token)
            assertEquals("p".takeUnless { path.startsWith("profiles") }, by?.profile, "each page's requests name its profile")
            when (path) {
                "profiles" -> """[{"id":"p","name":"Alex","has_pin":false}]"""
                "profiles/p/select" -> ""
                "libraries/l/items?sort=title&limit=60" -> """[{"id":"v","kind":"movie","title":"Bay"}]"""
                "items/v" -> """{"id":"v","kind":"movie","title":"Bay"}"""
                "items/v/playback-info?client=ios" -> {
                    assertTrue(Json.parseToJsonElement(body!!).jsonObject.getValue("caps").jsonObject.getValue("direct").jsonArray.isEmpty())
                    """{"item_id":"v","file_id":"f","stream_kind":"hls","stream_url":"/api/v1/movie","resume_position_ms":5100,"transcode_id":"t","subtitles":[]}"""
                }
                else -> {
                    val data = Json.parseToJsonElement(body!!).jsonObject
                    assertEquals("t", data["transcode_id"]?.jsonPrimitive?.content)
                    if (events.isNotEmpty()) assertEquals("s", data["session_id"]?.jsonPrimitive?.content)
                    events.add(path to data.getValue("position_ms").jsonPrimitive.long)
                    """{"session_id":"s"}"""
                }
            }
        }
        phone.select(phone.restore(record).single(), "")
        val own = phone.of("p")
        assertEquals("abc", own.server)
        val plan = own.plan(own.detail(own.library("l", TitleFilter(), null).single().id).id)
        val session = own.report(plan, plan.resumePositionMs)
        own.report(plan, 15100, session)
        own.report(plan, 16900, session, true)
        assertEquals(listOf("playback/start" to 5100L, "playback/progress" to 15100L, "playback/stopped" to 16900L), events)
    }

    @Test fun adminStopWinsOverHeartbeatOrMediaFailure() = runTest {
        for (mediaFirst in listOf(false, true)) {
            val events = mutableListOf<String>()
            val phone = Phone { _, path, body, _ ->
                when (path) {
                    "profiles" -> "[]"
                    "items/v/playback-info?client=ios" ->
                        """{"item_id":"v","file_id":"f","stream_kind":"hls","stream_url":"/api/v1/movie","resume_position_ms":5100,"subtitles":[]}"""
                    "playback/start" -> { events.add(path); """{"session_id":"s"}""" }
                    "playback/progress" -> {
                        events.add(path)
                        val report = Json.parseToJsonElement(body!!).jsonObject
                        assertEquals("s", report.getValue("session_id").jsonPrimitive.content)
                        assertEquals(15100L, report.getValue("position_ms").jsonPrimitive.long)
                        throw StoppedByAdmin()
                    }
                    else -> fail("Unexpected report: $path")
                }
            }
            phone.restore("""{"token":"fixture"}""")
            val reports = PlaybackReports(phone, phone.plan("v"))
            assertFalse(reports.event(5100, false))
            assertTrue(reports.event(15100, stopped = mediaFirst, failed = mediaFirst))
            assertTrue(reports.event(0, stopped = true))
            assertEquals(listOf("playback/start", "playback/progress"), events)
        }
    }

    @Test fun leavingBeforePlaybackReportsNothing() = runTest {
        val events = mutableListOf<Pair<String, Long>>()
        val phone = Phone { _, path, body, _ ->
            when (path) {
                "auth/devices/sign-in" -> if ("profile_id" in body!!) """{"token":"fixture"}"""
                    else """{"profiles":[{"id":"p","name":"Alex","has_pin":false}]}"""
                "items/v/playback-info?client=ios" ->
                    """{"item_id":"v","file_id":"f","stream_kind":"hls","stream_url":"/api/v1/movie","resume_position_ms":5100,"subtitles":[]}"""
                else -> {
                    events.add(path to Json.parseToJsonElement(body!!).jsonObject.getValue("position_ms").jsonPrimitive.long)
                    """{"session_id":"s"}"""
                }
            }
        }
        phone.signIn("alex", "pw", phone.signIn("alex", "pw").single())
        val plan = phone.plan("v")
        // Cancel in the caption picker, twice: the player stops before it plays.
        repeat(2) { PlaybackReports(phone, plan).event(5100, stopped = true) }
        assertEquals(emptyList(), events)
        // Playing: the player's first report starts the session.
        val reports = PlaybackReports(phone, plan)
        reports.event(5100, stopped = false)
        reports.event(15100, stopped = false)
        reports.event(16900, stopped = true)
        assertEquals(listOf("playback/start" to 5100L, "playback/progress" to 15100L, "playback/stopped" to 16900L), events)
    }

    @Test fun aFilmThatStandsStillSaysSo() = runTest {
        val events = mutableListOf<String>()
        var refuse = false
        val phone = Phone { _, path, body, _ ->
            when (path) {
                "profiles" -> "[]"
                "items/v/playback-info?client=ios" -> """{"item_id":"v","file_id":"f","stream_kind":"hls","stream_url":"/api/v1/movie","resume_position_ms":0,"subtitles":[]}"""
                else -> {
                    if (refuse) throw Unreachable()
                    val report = Json.parseToJsonElement(body!!).jsonObject
                    events.add("$path ${report["position_ms"]}" + if (report["moved"] == JsonPrimitive(false)) " still" else "")
                    """{"session_id":"s"}"""
                }
            }
        }
        phone.restore("""{"token":"fixture"}""")
        val reports = PlaybackReports(phone, phone.plan("v"))
        reports.event(0, false)
        refuse = true; assertFails { reports.event(9000, false) }; refuse = false
        // Paused, and closed hours later: another device may have moved on.
        reports.event(9000, false); reports.event(9000, false); reports.event(9000, true)
        assertEquals(listOf("playback/start 0", "playback/progress 9000", "playback/progress 9000 still", "playback/stopped 9000 still"), events)
    }

    @Test fun changingAudioKeepsTheSessionAndTheNextEpisodeStartsItsOwn() = runTest {
        val events = mutableListOf<String>()
        var refuse = false
        fun plan(id: String, transcode: String) = """{"item_id":"$id","file_id":"f$id","stream_kind":"hls","stream_url":"/api/v1/$transcode",
            "resume_position_ms":0,"transcode_id":"$transcode","subtitles":[],"next_episode":{"id":"w","title":"Next","kind":"episode"}}"""
        val phone = Phone { _, path, body, _ ->
            if (path == "profiles") return@Phone "[]"
            if (refuse) error("offline")
            when (path) {
                "items/v/playback-info?client=ios" -> plan("v", "t1")
                "items/v/playback-info?client=ios&audio=2" -> { events.add("plan audio 2"); plan("v", "t2") }
                "items/w/playback-info?client=ios" -> { events.add("plan w"); plan("w", "t3") }
                else -> {
                    val data = Json.parseToJsonElement(body!!).jsonObject
                    fun field(name: String) = data[name]?.jsonPrimitive?.content
                    events.add("${path.removePrefix("playback/")} ${field("item_id")} ${field("transcode_id")} ${field("position_ms")} ${field("session_id")}")
                    """{"session_id":"s${field("item_id")}"}"""
                }
            }
        }
        phone.restore("""{"token":"fixture"}""")
        val reports = PlaybackReports(phone, phone.plan("v"))
        reports.event(0, stopped = false)
        // Saved with the old stream before the new one is planned.
        assertEquals("t2", reports.audio(2, 7000).transcodeId)
        reports.event(9000, stopped = false)
        refuse = true
        assertFails { reports.audio(3, 9500) }
        refuse = false
        assertEquals("w", reports.next(12000).itemId)
        reports.event(0, stopped = false)
        assertEquals(listOf("start v t1 0 null", "progress v t1 7000 sv", "plan audio 2", "progress v t2 9000 sv",
            "stopped v t2 12000 sv", "plan w", "start w t3 0 null"), events)
    }

    @Test fun aStreamThatBrokeOffIsAskedForAgain() = runTest {
        val events = mutableListOf<String>()
        var stopped = false
        var now = 0L
        val phone = Phone { _, path, body, _ ->
            when {
                path == "profiles" -> "[]"
                "playback-info" in path -> {
                    events.add(path.removePrefix("items/").replace("/playback-info?client=ios", "") + if (body == PLAIN_CAPS) " plain" else "")
                    val episode = path.substringAfter("items/").substringBefore("/")
                    """{"item_id":"$episode","file_id":"f","stream_kind":"hls","stream_url":"/api/v1/s","resume_position_ms":0,"subtitles":[],"audio_stream_index":2,
                        "next_episode":{"id":"w","title":"Next","kind":"episode"}}"""
                }
                else -> {
                    events.add("${path.removePrefix("playback/")} ${Json.parseToJsonElement(body!!).jsonObject["position_ms"]}")
                    if (stopped) throw StoppedByAdmin()
                    """{"session_id":"s"}"""
                }
            }
        }
        phone.restore("""{"token":"fixture"}""")
        suspend fun open() = PlaybackReports(phone, phone.plan("v", caps = "all"), caps = "all") { now }.also { events.clear() }
        fun since() = events.toList().also { events.clear() }

        // A conversion that ended during a pause, twice in one film.
        var reports = open()
        reports.event(0, false)
        assertNotNull(reports.again(60_000)); reports.event(75_000, false); assertNotNull(reports.again(75_000))
        assertEquals(listOf("start 0", "progress 60000", "v&audio=2", "progress 75000", "progress 75000", "v&audio=2"), since())
        // And once more before it got anywhere.
        now = 120_000
        assertNotNull(reports.again(80_000))
        assertEquals(listOf("progress 80000", "v&audio=2"), since())
        // No further on, at once: what every phone plays, also for the next episode, and then no more.
        assertNotNull(reports.again(80_000)); assertNull(reports.again(80_000))
        assertEquals("w", reports.next(90_000).itemId)
        assertEquals(listOf("progress 80000", "v&audio=2 plain", "progress 80000", "stopped 90000", "w plain"), since())

        // One that the phone refuses at once.
        reports = open()
        assertNotNull(reports.again(5_000)); assertNull(reports.again(5_000))
        assertEquals(listOf("v&audio=2 plain"), since())

        // An admin's stop looks the same.
        reports = open()
        reports.event(0, false); stopped = true
        assertFailsWith<StoppedByAdmin> { reports.again(60_000) }
        assertEquals(listOf("start 0", "progress 60000"), since())
    }

    /** D158, D159: "Final Cut" is the film's second edition, in two parts. */
    @Test fun aFilmsPartsFollowOneAnotherInTheChosenEdition() = runTest {
        val events = mutableListOf<String>()
        val phone = Phone { _, path, body, _ ->
            when {
                path == "profiles" -> "[]"
                "playback-info" in path -> {
                    events.add(path.removePrefix("items/").replace("/playback-info?client=ios", ""))
                    if (path.startsWith("items/w")) """{"item_id":"w","file_id":"w1","stream_kind":"hls","stream_url":"/api/v1/w","resume_position_ms":0,"subtitles":[]}"""
                    else if ("part=2" in path) """{"item_id":"v","file_id":"c2","stream_kind":"hls","stream_url":"/api/v1/c2","resume_position_ms":0,"subtitles":[],"audio_stream_index":2,
                        "part":{"index":2,"count":2},"next_part":null,"next_episode":{"id":"w","title":"Next","kind":"episode"}}"""
                    else """{"item_id":"v","file_id":"c1","stream_kind":"hls","stream_url":"/api/v1/c1","resume_position_ms":0,"subtitles":[],"audio_stream_index":${if ("audio=2" in path) 2 else 1},
                        "part":{"index":1,"count":2},"next_part":{"file_id":"c2","index":2}}"""
                }
                else -> {
                    val data = Json.parseToJsonElement(body!!).jsonObject
                    events.add(listOf(path.removePrefix("playback/"), data["file_id"]?.jsonPrimitive?.content, data["position_ms"]).joinToString(" "))
                    """{"session_id":"s"}"""
                }
            }
        }
        phone.restore("""{"token":"fixture"}""")
        val reports = PlaybackReports(phone, phone.plan("v", file = "cut"), edition = "cut")
        reports.event(0, stopped = false)
        reports.audio(2, 5000)
        assertEquals("c2", reports.next(25_000).fileId)
        reports.event(0, stopped = false)
        reports.audio(1, 9000)
        assertEquals("w", reports.next(40_000).itemId)
        reports.audio(1, 0)
        assertEquals(listOf("v&file_id=cut", "start c1 0", "progress c1 5000", "v&audio=2&file_id=c1&part=1", "stopped c1 25000",
            "v&audio=2&file_id=c2&part=2", "start c2 0", "progress c2 9000", "v&audio=1&file_id=c2&part=2", "stopped c2 40000", "w", "w&audio=1"), events)
    }

    /** D189: the list goes with every plan, whatever it was asked for. */
    @Test fun aPlaylistGoesOnThroughItsTitles() = runTest {
        val phone = Phone { _, path, _, _ ->
            if (path == "profiles") return@Phone "[]"
            val id = path.substringAfter("items/").substringBefore("/")
            val part = if (id != "v") "" else if ("part=2" in path) ""","part":{"index":2,"count":2}""" else ""","part":{"index":1,"count":2},"next_part":{"file_id":"f2","index":2}"""
            if ("playback-info" !in path) """{"session_id":"s"}""" else """{"item_id":"$id","file_id":"f","stream_kind":"hls","stream_url":"/api/v1/s","resume_position_ms":0,"subtitles":[],
                "autoplay_next":false,"next_episode":{"id":"e","title":"Next","kind":"episode"}$part}"""
        }
        phone.restore("""{"token":"fixture"}""")
        val list = listOf("v", "w", "x").map { Video(id = it, title = it, kind = "movie") }
        assertEquals("x", PlaybackReports(phone, phone.plan("w"), list = list).plan.nextEpisode?.id)
        val reports = PlaybackReports(phone, phone.plan("v"), list = list)
        assertNotNull(reports.plan.nextPart)
        assertEquals("w" to true, reports.next(9_000).run { nextEpisode?.id to autoplayNext })
        assertEquals("w", reports.audio(2, 0).nextEpisode?.id)
        assertEquals("w" to "x", reports.next(9_000).run { itemId to nextEpisode?.id })
        reports.event(0, stopped = false)
        assertEquals("x", reports.again(1_000)?.nextEpisode?.id)
        assertEquals("x" to null, reports.next(9_000).run { itemId to nextEpisode?.id })
    }

    @Test fun onlyAdminAccountsAreOfferedTheWebAdmin() = runTest {
        for (role in listOf(true, false)) {
            val phone = Phone { _, path, body, _ ->
                when (path) {
                    "auth/devices/sign-in" -> if ("profile_id" in body!!)
                            """{"token":"fixture","user":{"id":"u","username":"alex","is_admin":false}}"""
                        else """{"user":{"id":"u","username":"alex","is_admin":$role},"profiles":[{"id":"p","name":"Alex","has_pin":false}]}"""
                    "server/identity" -> """{"server_id":"abc"}"""
                    "server/addresses" -> "{}"
                    else -> "[]"
                }
            }
            phone.signIn("alex", "pw", phone.signIn("alex", "pw").single())
            assertEquals(role, phone.admin)
            val reopened = Phone { _, _, _, _ -> "[]" }
            reopened.restore(phone.save())
            assertEquals(role, reopened.admin)
        }
        // Saved before the role was kept: offered, and the web admin decides.
        val older = Phone { _, _, _, _ -> "[]" }
        older.restore("""{"token":"fixture"}""")
        assertTrue(older.admin)
    }
}
