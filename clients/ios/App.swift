import UIKit
import AVKit
import Security
import WebKit
import MediaPlayer
import CryptoKit
import Network
import ParlourSpike

private final class NoRedirect: NSObject, URLSessionTaskDelegate {
    func urlSession(_ session: URLSession, task: URLSessionTask,
                    willPerformHTTPRedirection response: HTTPURLResponse,
                    newRequest request: URLRequest, completionHandler: @escaping (URLRequest?) -> Void) {
        completionHandler(nil)
    }
}

final class Connection: NSObject, Transport {
    private let session = URLSession(configuration: .ephemeral, delegate: NoRedirect(), delegateQueue: .main)
    /// Keeps pictures between runs (D166). The server is asked whether each one changed.
    private let pictures: URLSession = {
        let setup = URLSessionConfiguration.ephemeral
        let folder = FileManager.default.urls(for: .cachesDirectory, in: .userDomainMask)[0].appendingPathComponent("pictures")
        setup.urlCache = URLCache(memoryCapacity: 0, diskCapacity: 100_000_000, directory: folder)
        return URLSession(configuration: setup, delegate: NoRedirect(), delegateQueue: .main)
    }()
    weak var root: UIViewController?
    private weak var watching: Watch?
    private weak var tuned: LiveWatch?
    private lazy var narration = Narration()
    private let keys: [String: Any] = [kSecClass as String: kSecClassGenericPassword,
                                      kSecAttrService as String: "org.parlour.phone"]

    func entries() -> [String] {
        var query = keys
        query[kSecMatchLimit as String] = kSecMatchLimitAll
        query[kSecReturnAttributes as String] = true
        var result: CFTypeRef?
        guard SecItemCopyMatching(query as CFDictionary, &result) == errSecSuccess,
              let rows = result as? [[String: Any]] else { return [] }
        return rows.compactMap { $0[kSecAttrAccount as String] as? String }.sorted()
    }

    func load(address: String) -> String? {
        var query = keys
        query[kSecAttrAccount as String] = address
        query[kSecReturnData as String] = true
        var result: CFTypeRef?
        guard SecItemCopyMatching(query as CFDictionary, &result) == errSecSuccess,
              let data = result as? Data else { return nil }
        return String(data: data, encoding: .utf8)
    }

    func store(address: String, record: String?) -> Bool {
        var query = keys
        query[kSecAttrAccount as String] = address
        guard let record else {
            // Forget also drops the web admin's sign-in (D120), for every server:
            // it may have been opened on another of this one's addresses.
            WKWebsiteDataStore.default().removeData(ofTypes: WKWebsiteDataStore.allWebsiteDataTypes(), modifiedSince: .distantPast) {}
            return SecItemDelete(query as CFDictionary) == errSecSuccess
        }
        let data = [kSecValueData as String: Data(record.utf8)]
        let status = SecItemUpdate(query as CFDictionary, data as CFDictionary)
        guard status == errSecItemNotFound else { return status == errSecSuccess }
        query[kSecAttrAccessible as String] = kSecAttrAccessibleWhenUnlockedThisDeviceOnly
        query[kSecValueData as String] = Data(record.utf8)
        return SecItemAdd(query as CFDictionary, nil) == errSecSuccess
    }

    func play(origin: String, plan: Plan, viewing: Viewing) {
        guard let root else {
            viewing.report(position: plan.resumePositionMs, stopped: true, failed: true); return
        }
        narration.yield()
        let screen = Watch(origin: origin, session: session, plan: plan, viewing: viewing)
        watching = screen
        screen.modalPresentationStyle = .fullScreen
        root.present(screen, animated: true)
    }

    func watch(live: LiveTv) {
        guard let root else { return }
        // A second tap before the screen is up.
        guard tuned == nil, root.presentedViewController == nil else { return }
        narration.yield()
        let screen = LiveWatch(live: live)
        tuned = screen
        screen.modalPresentationStyle = .fullScreen
        root.present(screen, animated: true)
    }

    func speaker() -> Speaker { narration }
    func files() -> KeptFiles { Downloads.shared }

    /// D120: the web UI's own pages for admins, signed in separately.
    func admin(origin: String, page: String, closed: @escaping () -> Void) {
        guard let root, let url = URL(string: origin) else { return }
        let screen = UINavigationController(rootViewController: Admin(origin: url, page: page, closed: closed))
        screen.modalPresentationStyle = .fullScreen
        screen.overrideUserInterfaceStyle = .dark
        root.present(screen, animated: true)
    }

    /// Posters on TMDB (D125). Never sends the sign-in.
    func picture(address: String, done: @escaping (String?) -> Void) {
        guard let url = URL(string: address), url.scheme == "https" else { done(nil); return }
        pictures.dataTask(with: URLRequest(url: url, timeoutInterval: 20)) { data, response, _ in
            done((response as? HTTPURLResponse)?.statusCode == 200 ? data?.base64EncodedString() : nil)
        }.resume()
    }

    /// A payment address's server (D53). Never sends the sign-in. Follows it to another https address, as shows with their own domain ask.
    private let outside = URLSession(configuration: .ephemeral)
    func fetch(address: String, done: @escaping (String?) -> Void) {
        guard let url = URL(string: address), url.scheme == "https" else { done(nil); return }
        outside.dataTask(with: URLRequest(url: url, timeoutInterval: 20)) { data, response, _ in
            let good = (response as? HTTPURLResponse)?.statusCode == 200 && response?.url?.scheme == "https"
            DispatchQueue.main.async { done(good ? data.map { String(decoding: $0, as: UTF8.self) } : nil) }
        }.resume()
    }

    func line(address: String, done: @escaping (Line?) -> Void) {
        guard let url = URL(string: address), url.scheme == "wss" else { done(nil); return }
        done(WalletLine(outside.webSocketTask(with: url)))
    }

    /// Wallets, apart from the sign-ins that `entries` lists.
    private func wallet(_ name: String?) -> [String: Any] {
        var query: [String: Any] = [kSecClass as String: kSecClassGenericPassword, kSecAttrService as String: "org.parlour.wallet"]
        if let name { query[kSecAttrAccount as String] = name }
        return query
    }

    func secret(name: String) -> String? {
        var query = wallet(name)
        query[kSecReturnData as String] = true
        var result: CFTypeRef?
        guard SecItemCopyMatching(query as CFDictionary, &result) == errSecSuccess, let data = result as? Data else { return nil }
        return String(data: data, encoding: .utf8)
    }

    func keepSecret(name: String, text: String?) -> Bool {
        var query = wallet(name)
        guard let text else {
            let status = SecItemDelete(query as CFDictionary)
            return status == errSecSuccess || status == errSecItemNotFound
        }
        let status = SecItemUpdate(query as CFDictionary, [kSecValueData as String: Data(text.utf8)] as CFDictionary)
        guard status == errSecItemNotFound else { return status == errSecSuccess }
        // A payment can finish just after the phone locks.
        query[kSecAttrAccessible as String] = kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly
        query[kSecValueData as String] = Data(text.utf8)
        return SecItemAdd(query as CFDictionary, nil) == errSecSuccess
    }

    func forgetSecrets(prefix: String) {
        var query = wallet(nil)
        query[kSecMatchLimit as String] = kSecMatchLimitAll
        query[kSecReturnAttributes as String] = true
        var result: CFTypeRef?
        guard SecItemCopyMatching(query as CFDictionary, &result) == errSecSuccess, let rows = result as? [[String: Any]] else { return }
        rows.compactMap { $0[kSecAttrAccount as String] as? String }.filter { $0.hasPrefix(prefix) }.forEach { _ = keepSecret(name: $0, text: nil) }
    }

    /// R21-04: an admin stopped the session; close the player as if Done.
    func close() { watching?.close() }

    func send(origin: String, path: String, method: String, body: String?, by: Signed?,
              done: @escaping (String?, String?) -> Void) {
        guard let url = URL(string: origin), url.scheme?.lowercased() == "https",
              let host = url.host, !host.isEmpty, url.user == nil, url.password == nil,
              url.query == nil, url.fragment == nil, url.path.isEmpty || url.path == "/" else {
            done(nil, "Enter an HTTPS address without a path.")
            return
        }
        guard let endpoint = URL(string: "/api/v1/" + path, relativeTo: url) else {
            done(nil, "Invalid API path."); return
        }
        var request = URLRequest(url: endpoint.absoluteURL,
            // A channel's tuner can take the server 45 seconds.
            timeoutInterval: path.hasPrefix("livetv/") && path.contains("/playback-info") ? 60 : 20)
        request.httpMethod = method
        if let body {
            request.httpBody = Data(body.utf8)
            request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        }
        if let by { request.setValue("Bearer " + by.token, forHTTPHeaderField: "Authorization") }
        if let profile = by?.profile { request.setValue(profile, forHTTPHeaderField: "X-Parlour-Profile") }
        // Posters, channel logos and programme icons.
        let picture = ["/artwork", "/logo", "/icon"].contains(where: path.contains)
        (picture ? pictures : session).dataTask(with: request) { data, response, _ in
            let status = (response as? HTTPURLResponse)?.statusCode ?? 0
            switch status {
            case 200...299:
                if picture {
                    done(data?.base64EncodedString(), nil)
                    return
                }
                done(String(decoding: data ?? Data(), as: UTF8.self), nil)
            case 401: done(nil, "Check your username, password or profile PIN.")
            case 429: done(nil, "Too many attempts. Wait before retrying.")
            // R21-04: keep in sync with STOPPED_BY_ADMIN in PhoneController.kt.
            case 409 where path == "playback/progress": done(nil, "stopped-by-admin")
            case 412: done(nil, "other-profile") // OTHER_PROFILE there.
            case 503 where method == "HEAD": done(nil, "not-ready") // NOT_READY there.
            // The server says which limit was reached, or what is not set up (D125).
            case 400...599 where status != 500 && (path.hasPrefix("requests") || path.hasPrefix("discover/")):
                done(nil, reason(data) ?? "Could not reach Parlour. Check the address and connection.")
            // Why a channel or station can't play: its tuners, provider or format (D126). Without
            // a reason a proxy answers, the server doesn't.
            case 400...599 where status != 404 && status != 500 && path.hasPrefix("livetv/"):
                done(nil, reason(data) ?? "unreachable")
            // Before signing in, these more likely mean the wrong address.
            case 400 where by != nil: done(nil, "The server did not accept that.")
            case 409 where path.hasPrefix("profiles/"): done(nil, "You already have a profile with that name.")
            // Both in words by PhoneController.kt. 502 to 504: a proxy answers, the server doesn't.
            case 404 where by != nil: done(nil, "gone")
            case 0, 502, 503, 504: done(nil, "unreachable")
            case 409 where by != nil: done(nil, "That changed somewhere else. Check it and try again.")
            default: done(nil, "Could not reach Parlour. Check the address and connection.")
            }
        }.resume()
    }
}

/// A wallet's relay (D53). Keeps the app awake for a payment that was begun.
private final class WalletLine: NSObject, Line {
    private let task: URLSessionWebSocketTask
    private var awake = UIBackgroundTaskIdentifier.invalid

    init(_ task: URLSessionWebSocketTask) {
        self.task = task
        super.init()
        awake = UIApplication.shared.beginBackgroundTask { [weak self] in self?.close() }
        task.resume()
    }

    func send(text: String, done: @escaping (KotlinBoolean) -> Void) {
        task.send(.string(text)) { error in DispatchQueue.main.async { done(KotlinBoolean(bool: error == nil)) } }
    }

    func next(done: @escaping (String?) -> Void) {
        task.receive { result in
            var text: String?
            if case .success(.string(let said)) = result { text = said }
            DispatchQueue.main.async { done(text) }
        }
    }

    func close() {
        task.cancel(with: .normalClosure, reason: nil)
        if awake != .invalid { UIApplication.shared.endBackgroundTask(awake); awake = .invalid }
    }
}

/// The download folder, and the transfers into it. iOS runs those by itself, so
/// they go on while the phone is locked or the app is gone.
private final class Downloads: NSObject, KeptFiles, URLSessionDownloadDelegate {
    static let shared = Downloads()
    let root: URL
    /// Set when iOS starts the app only to hear that transfers are done.
    var finished: (() -> Void)?
    private var session: URLSession!
    private var running = [String: Int64]()
    /// What interrupted transfers go on from. iOS ends them all when the app is swiped away.
    private var rests = [String: Data]()
    private var waiting: [() -> Void]? = []
    private let network = NWPathMonitor()

    override init() {
        root = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0].appendingPathComponent("downloads", isDirectory: true)
        super.init()
        try? FileManager.default.createDirectory(at: root, withIntermediateDirectories: true)
        var values = URLResourceValues()
        values.isExcludedFromBackup = true
        var folder = root
        try? folder.setResourceValues(values)
        let setup = URLSessionConfiguration.background(withIdentifier: "com.nuniesmith.parlour.downloads")
        // As long as a film's address works. A book's stops after six hours, and is asked for again.
        setup.timeoutIntervalForResource = 24 * 3600
        network.start(queue: .main)
        // Its own queue: checking a large file takes seconds.
        session = URLSession(configuration: setup, delegate: self, delegateQueue: nil)
        session.getAllTasks { tasks in DispatchQueue.main.async {
            for task in tasks { if let path = self.target(task)?.path { self.running[path] = task.countOfBytesReceived } }
            let calls = self.waiting ?? []
            self.waiting = nil
            calls.forEach { $0() }
        } }
    }

    /// Where a transfer goes, and the SHA-256 it must have.
    private func target(_ task: URLSessionTask) -> (path: String, sha256: String)? {
        let parts = task.taskDescription?.split(separator: "\n").map(String.init) ?? []
        return parts.count == 2 ? (parts[0], parts[1]) : nil
    }

    func folders() -> [String] { ((try? FileManager.default.contentsOfDirectory(atPath: root.path)) ?? []).sorted() }

    func read(path: String) -> String? { try? String(contentsOf: root.appendingPathComponent(path), encoding: .utf8) }

    func write(path: String, text: String?) -> Bool {
        let file = root.appendingPathComponent(path)
        do {
            guard let text else { try FileManager.default.removeItem(at: file); return true }
            try FileManager.default.createDirectory(at: file.deletingLastPathComponent(), withIntermediateDirectories: true)
            try Data(text.utf8).write(to: file, options: .atomic)
            return true
        } catch { return false }
    }

    func has(path: String) -> Bool { FileManager.default.fileExists(atPath: root.appendingPathComponent(path).path) }

    func metered() -> Bool { network.currentPath.isExpensive }

    func free() -> Int64 {
        // Counts what iOS would clear for something the user asked for.
        let values = try? root.resourceValues(forKeys: [.volumeAvailableCapacityForImportantUsageKey, .volumeAvailableCapacityKey])
        return max(values?.volumeAvailableCapacityForImportantUsage ?? 0, Int64(values?.volumeAvailableCapacity ?? 0))
    }

    func fetch(path: String, url: String, sha256: String, wifi: Bool) {
        guard running[path] == nil, let url = URL(string: url), url.scheme == "https" else { return }
        var request = URLRequest(url: url)
        request.allowsCellularAccess = !wifi
        request.allowsExpensiveNetworkAccess = !wifi
        // A rest has the address it began with. When that has run out, the next try starts again.
        let task = rests.removeValue(forKey: path).map(session.downloadTask(withResumeData:)) ?? session.downloadTask(with: request)
        task.taskDescription = path + "\n" + sha256
        running[path] = 0
        task.resume()
    }

    func arrived(path: String) -> Int64 { running[path] ?? -1 }

    func cancel(folder: String) {
        // What is asked for next can be allowed on another network.
        rests = rests.filter { !$0.key.hasPrefix(folder + "/") }
        session.getAllTasks { tasks in
            for task in tasks where self.target(task)?.path.hasPrefix(folder + "/") == true { task.cancel() }
        }
    }

    func whenReady(done: @escaping () -> Void) {
        if waiting == nil { done() } else { waiting?.append(done) }
    }

    func urlSession(_ session: URLSession, downloadTask: URLSessionDownloadTask, didWriteData bytesWritten: Int64,
                    totalBytesWritten: Int64, totalBytesExpectedToWrite: Int64) {
        guard let path = target(downloadTask)?.path else { return }
        DispatchQueue.main.async { if self.running[path] != nil { self.running[path] = totalBytesWritten } }
    }

    func urlSession(_ session: URLSession, downloadTask: URLSessionDownloadTask, didFinishDownloadingTo location: URL) {
        // The SHA-256 alone decides. The answer's status is 206 after an interruption.
        guard let (path, sha256) = target(downloadTask), digest(location) == sha256 else { return }
        // Fails when the download was removed meanwhile, with its folder.
        try? FileManager.default.moveItem(at: location, to: root.appendingPathComponent(path))
    }

    func urlSession(_ session: URLSession, task: URLSessionTask, didCompleteWithError error: Error?) {
        guard let path = target(task)?.path else { return }
        let rest = (error as? URLError)?.downloadTaskResumeData
        DispatchQueue.main.async { self.running[path] = nil; self.rests[path] = rest }
    }

    func urlSessionDidFinishEvents(forBackgroundURLSession session: URLSession) {
        DispatchQueue.main.async { self.finished?(); self.finished = nil }
    }

    private func digest(_ file: URL) -> String? {
        guard let handle = try? FileHandle(forReadingFrom: file) else { return nil }
        defer { try? handle.close() }
        var hash = SHA256()
        do {
            while try autoreleasepool(invoking: {
                guard let part = try handle.read(upToCount: 1 << 20), !part.isEmpty else { return false }
                hash.update(data: part)
                return true
            }) {}
        } catch { return nil }
        return hash.finalize().map { String(format: "%02x", $0) }.joined()
    }
}

/// The message in one of the server's error answers.
private func reason(_ data: Data?) -> String? {
    let answer = data.flatMap { try? JSONSerialization.jsonObject(with: $0) } as? [String: Any]
    return (answer?["error"] as? [String: Any])?["message"] as? String
}

/// Keeps the app running a little longer in the background, to save a place or
/// to start playing again.
private func stayAwake(_ seconds: Double) {
    var task = UIBackgroundTaskIdentifier.invalid
    let end = { UIApplication.shared.endBackgroundTask(task); task = .invalid }
    task = UIApplication.shared.beginBackgroundTask(expirationHandler: end)
    DispatchQueue.main.asyncAfter(deadline: .now() + seconds) { if task != .invalid { end() } }
}

/// Notices a live stream that has stopped arriving: iOS waits for it forever.
private struct Stall {
    private var since: Date?
    mutating func stuck(_ player: AVPlayer) -> Bool {
        guard player.timeControlStatus == .waitingToPlayAtSpecifiedRate else { since = nil; return false }
        since = since ?? Date()
        guard Date().timeIntervalSince(since!) > 20 else { return false }
        since = nil
        return true
    }
}

/// Plays audiobooks, podcasts, music and radio, one after another, with the lock
/// screen's controls. `BookPlayer`, `MusicPlayer` and `RadioPlayer` (shared Kotlin) decide what plays.
private final class Narration: NSObject, Speaker {
    private let player = AVQueuePlayer()
    /// The song that follows the current one by itself.
    private var following: AVPlayerItem?
    private var followingStatus: NSKeyValueObservation?
    private var events: SpeakerEvents?
    private var watches = [NSKeyValueObservation]()
    private var status: NSKeyValueObservation?
    /// Where a load or seek is heading; the player reports the old place until it lands.
    private var target: Int64?
    private var ready = false
    private var wanted = false
    private var speed: Float = 1
    private var interrupted = false
    private var artwork: MPMediaItemArtwork?
    private var commands = [(MPRemoteCommand, Any)]()
    private var back = 30
    private let session = URLSession(configuration: .ephemeral, delegate: NoRedirect(), delegateQueue: .main)
    private var opening: URLSessionTask?
    /// A radio station: no place, no speed, and nothing to skip.
    private var live = false
    /// Songs: next and previous in place of the skips.
    private var music: Bool { back == 0 && !live }
    private var stall = Stall()
    private var checks: Timer?
    private var pausedAt = Date.distantPast

    override init() {
        super.init()
        player.automaticallyWaitsToMinimizeStalling = true
        watches.append(player.observe(\.timeControlStatus) { [weak self] player, _ in
            DispatchQueue.main.async { self?.changed() }
        })
        watches.append(player.observe(\.currentItem) { [weak self] _, _ in
            DispatchQueue.main.async { self?.moved() }
        })
        let center = NotificationCenter.default
        center.addObserver(self, selector: #selector(interruption), name: AVAudioSession.interruptionNotification, object: nil)
        center.addObserver(self, selector: #selector(finished), name: AVPlayerItem.didPlayToEndTimeNotification, object: nil)
        center.addObserver(self, selector: #selector(broke), name: AVPlayerItem.failedToPlayToEndTimeNotification, object: nil)
    }

    private func changed() {
        // Between two songs the player rests, but the music doesn't.
        let playing = player.timeControlStatus != .paused || music && wanted && target != nil
        if !playing {
            // Time to save the place before iOS suspends a locked phone's app.
            stayAwake(10)
        }
        events?.playing(now: playing)
    }

    func listen(events: SpeakerEvents?, back: Int32) {
        self.events = events
        self.back = Int(back)
        player.volume = 1
    }

    func volume(share: Double) { player.volume = Float(share) }

    func load(url: String, position: Int64, play: Bool, speed: Double) {
        // Without a scheme, it is a file in the download folder.
        guard let url = address(url) else { events?.failed(); return }
        live = false
        opening?.cancel()
        opening = nil
        self.speed = Float(speed)
        ready = false
        wanted = false
        target = position
        // At a song's end the next one follows without a pause between.
        player.actionAtItemEnd = music ? .none : .pause
        empty()
        if play { self.play(speed: speed) }
        guard !url.isFileURL, url.path.contains("/podcast-episodes/"), url.lastPathComponent == "stream" else { open(url); return }
        // An episode the server doesn't have redirects to its publisher. iOS refuses
        // plain HTTP, so ask for the same address over HTTPS, as browsers do.
        var request = URLRequest(url: url, timeoutInterval: 20)
        request.httpMethod = "HEAD"
        let task = session.dataTask(with: request) { [weak self] _, response, error in
            if (error as? URLError)?.code == .cancelled { return }
            let answer = response as? HTTPURLResponse
            let away = (300...399).contains(answer?.statusCode ?? 0) ? answer?.value(forHTTPHeaderField: "Location") : nil
            var target = away.flatMap { URLComponents(string: $0) }
            if target?.scheme?.lowercased() == "http" { target?.scheme = "https" }
            self?.open(target?.url ?? url)
        }
        opening = task
        task.resume()
    }

    private func address(_ url: String) -> URL? {
        url.contains("://") ? URL(string: url) : Downloads.shared.root.appendingPathComponent(url)
    }

    private func empty() {
        following = nil
        followingStatus = nil
        player.removeAllItems()
    }

    func next(url: String?) -> Bool {
        if let following {
            if player.currentItem === following { return false }
            leaveOut(following)
        }
        guard let url, let url = address(url), player.currentItem != nil else { return url == nil }
        let item = AVPlayerItem(url: url)
        item.audioTimePitchAlgorithm = .timeDomain
        followingStatus = item.observe(\.status) { [weak self] item, _ in
            DispatchQueue.main.async {
                guard let self, self.following === item, self.player.currentItem !== item, item.status == .failed else { return }
                // It is loaded again when it is due, and says then what is wrong.
                self.leaveOut(item)
            }
        }
        following = item
        player.insert(item, after: nil)
        player.actionAtItemEnd = .advance
        return true
    }

    private func leaveOut(_ item: AVPlayerItem) {
        following = nil
        followingStatus = nil
        player.actionAtItemEnd = .none
        player.remove(item)
    }

    private func moved() {
        guard let item = following, player.currentItem === item else { return }
        following = nil
        followingStatus = nil
        player.actionAtItemEnd = .none
        target = nil
        ready = false
        // It may still have to load, in silence.
        stayAwake(30)
        watch(item)
        events?.moved()
    }

    /// Learns when the current item can play, and goes to where it should start.
    private func watch(_ item: AVPlayerItem) {
        status = item.observe(\.status, options: .initial) { [weak self] item, _ in
            DispatchQueue.main.async {
                guard let self, self.player.currentItem === item, !self.ready else { return }
                if item.status == .failed { self.events?.failed() }
                if item.status == .readyToPlay { self.ready = true; if let target = self.target { self.seek(position: target) } }
            }
        }
    }

    func live(url: String) {
        guard let url = URL(string: url) else { events?.failed(); return }
        live = true
        speed = 1
        ready = false
        target = nil
        empty()
        player.actionAtItemEnd = .pause
        stall = Stall()
        let item = AVPlayerItem(url: url)
        status = item.observe(\.status) { [weak self] item, _ in
            DispatchQueue.main.async {
                guard let self, self.player.currentItem === item, item.status == .failed else { return }
                self.lost()
            }
        }
        player.replaceCurrentItem(with: item)
        play(speed: 1)
        checks?.invalidate()
        checks = Timer.scheduledTimer(withTimeInterval: 2, repeats: true) { [weak self] _ in
            guard let self, self.stall.stuck(self.player) else { return }
            self.lost()
        }
    }

    private func lost() {
        // With no sound, a locked phone would suspend the app before it can ask again.
        if live { stayAwake(30) }
        events?.failed()
    }

    private func open(_ url: URL) {
        opening = nil
        let item = AVPlayerItem(url: url)
        item.audioTimePitchAlgorithm = .timeDomain
        player.replaceCurrentItem(with: item)
        watch(item)
    }

    func play(speed: Double) {
        self.speed = Float(speed)
        wanted = true
        takeCommands()
        do {
            try AVAudioSession.sharedInstance().setCategory(.playback, mode: live || music ? .default : .spokenAudio, policy: .longFormAudio)
            try AVAudioSession.sharedInstance().setActive(true)
        } catch { events?.failed(); return }
        if target == nil { go() }
    }

    private func go() {
        player.defaultRate = speed
        player.rate = speed
    }

    func pause() {
        if wanted { pausedAt = Date() }
        wanted = false
        player.pause()
        guard live else { return }
        // Even paused, a live item keeps asking for its stream and holds the tuner.
        checks?.invalidate()
        player.replaceCurrentItem(with: nil)
    }

    func seek(position: Int64) {
        target = position
        guard ready else { return }
        player.seek(to: CMTime(value: position, timescale: 1000), toleranceBefore: .zero, toleranceAfter: .zero) { [weak self] done in
            DispatchQueue.main.async {
                guard let self, done, self.target == position else { return }
                self.target = nil
                if self.wanted && self.player.timeControlStatus == .paused { self.go() }
            }
        }
    }

    func place() -> Int64 {
        let time = player.currentTime().seconds
        return target ?? (time.isFinite ? max(0, Int64(time * 1000)) : 0)
    }

    func length() -> Int64 {
        let length = player.currentItem?.duration.seconds ?? 0
        return ready && length.isFinite ? Int64(length * 1000) : 0
    }

    func show(title: String, book: Book, elapsed: Int64, length: Int64, speed: Double, playing: Bool) {
        guard !commands.isEmpty else { return }
        var info: [String: Any] = [
            MPMediaItemPropertyTitle: title,
            MPMediaItemPropertyAlbumTitle: book.title,
            MPMediaItemPropertyArtist: book.authors.joined(separator: ", "),
            MPMediaItemPropertyPlaybackDuration: Double(length) / 1000,
            MPNowPlayingInfoPropertyElapsedPlaybackTime: Double(elapsed) / 1000,
            MPNowPlayingInfoPropertyDefaultPlaybackRate: speed,
            MPNowPlayingInfoPropertyPlaybackRate: playing ? speed : 0]
        info[MPMediaItemPropertyArtwork] = artwork
        MPNowPlayingInfoCenter.default().nowPlayingInfo = info
    }

    func station(name: String, title: String?, playing: Bool) {
        guard !commands.isEmpty else { return }
        var info: [String: Any] = [
            MPMediaItemPropertyTitle: title ?? name,
            MPNowPlayingInfoPropertyIsLiveStream: true,
            MPNowPlayingInfoPropertyPlaybackRate: playing ? 1.0 : 0.0]
        if title != nil { info[MPMediaItemPropertyArtist] = name }
        info[MPMediaItemPropertyArtwork] = artwork
        MPNowPlayingInfoCenter.default().nowPlayingInfo = info
    }

    func song(title: String, artist: String, album: String, elapsed: Int64, length: Int64, playing: Bool) {
        guard !commands.isEmpty else { return }
        var info: [String: Any] = [
            MPMediaItemPropertyTitle: title,
            MPMediaItemPropertyAlbumTitle: album,
            MPMediaItemPropertyArtist: artist,
            MPMediaItemPropertyPlaybackDuration: Double(length) / 1000,
            MPNowPlayingInfoPropertyElapsedPlaybackTime: Double(elapsed) / 1000,
            MPNowPlayingInfoPropertyPlaybackRate: playing ? 1.0 : 0.0]
        info[MPMediaItemPropertyArtwork] = artwork
        MPNowPlayingInfoCenter.default().nowPlayingInfo = info
    }

    func cover(data: String?) {
        let image = data.flatMap { Data(base64Encoded: $0) }.flatMap { UIImage(data: $0) }
        artwork = image.map { image in MPMediaItemArtwork(boundsSize: image.size) { _ in image } }
        MPNowPlayingInfoCenter.default().nowPlayingInfo?[MPMediaItemPropertyArtwork] = artwork
    }

    func close() {
        yield()
        opening?.cancel()
        opening = nil
        status = nil
        target = nil
        artwork = nil
        empty()
        try? AVAudioSession.sharedInstance().setActive(false, options: .notifyOthersOnDeactivation)
    }

    /// A video takes over: pause, and leave it the lock screen until Play.
    func yield() {
        pause()
        for (command, target) in commands { command.removeTarget(target) }
        commands = []
        MPNowPlayingInfoCenter.default().nowPlayingInfo = nil
    }

    private func takeCommands() {
        guard commands.isEmpty else { return }
        let center = MPRemoteCommandCenter.shared()
        if !live && !music { center.skipBackwardCommand.preferredIntervals = [NSNumber(value: back)] }
        center.skipForwardCommand.preferredIntervals = [30]
        func on(_ command: MPRemoteCommand, _ act: @escaping (SpeakerEvents, MPRemoteCommandEvent) -> Void) {
            commands.append((command, command.addTarget { [weak self] event in
                guard let events = self?.events else { return .commandFailed }
                act(events, event)
                return .success
            }))
        }
        on(center.playCommand) { events, _ in stayAwake(30); events.remotePlay() }
        on(center.pauseCommand) { events, _ in events.remotePause() }
        on(center.togglePlayPauseCommand) { [weak self] events, _ in
            if self?.player.timeControlStatus == .paused { stayAwake(30); events.remotePlay() } else { events.remotePause() }
        }
        guard !live else { return }
        if music {
            on(center.previousTrackCommand) { events, _ in stayAwake(30); events.remotePrevious() }
            on(center.nextTrackCommand) { events, _ in stayAwake(30); events.remoteNext() }
        } else {
            on(center.skipBackwardCommand) { [weak self] events, _ in events.remoteSkip(seconds: -Int32(self?.back ?? 30)) }
            on(center.skipForwardCommand) { events, _ in events.remoteSkip(seconds: 30) }
        }
        on(center.changePlaybackPositionCommand) { events, event in
            guard let event = event as? MPChangePlaybackPositionCommandEvent else { return }
            events.remoteSeek(position: Int64(event.positionTime * 1000))
        }
    }

    @objc private func finished(_ note: Notification) {
        DispatchQueue.main.async {
            guard let item = note.object as? AVPlayerItem, item === self.player.currentItem else { return }
            if self.following != nil {
                // `moved` tells of the next song, unless it was lined up too late to follow.
                DispatchQueue.main.asyncAfter(deadline: .now() + 0.5) { if item === self.player.currentItem, self.target == nil { stayAwake(30); self.events?.ended() } }
                return
            }
            // The next song has to load before a locked phone would suspend the app.
            if self.music { stayAwake(30) }
            self.events?.ended()
        }
    }

    @objc private func broke(_ note: Notification) {
        DispatchQueue.main.async { if note.object as? AVPlayerItem === self.player.currentItem { self.lost() } }
    }

    /// A call or an alarm. iOS pauses the player itself; go on after it if iOS says so.
    @objc private func interruption(_ note: Notification) {
        let kind = (note.userInfo?[AVAudioSessionInterruptionTypeKey] as? UInt).flatMap(AVAudioSession.InterruptionType.init)
        let options = AVAudioSession.InterruptionOptions(rawValue: note.userInfo?[AVAudioSessionInterruptionOptionKey] as? UInt ?? 0)
        DispatchQueue.main.async {
            // A station has already stopped by now.
            if kind == .began { self.interrupted = self.wanted || self.live && Date().timeIntervalSince(self.pausedAt) < 1 }
            else if self.interrupted {
                self.interrupted = false
                if options.contains(.shouldResume) { stayAwake(30); self.events?.remotePlay() }
            }
        }
    }
}

private struct Cue {
    let start, end: Double
    let text: String
}

private func parseVTT(_ text: String) -> [Cue] {
    func seconds(_ stamp: Substring) -> Double? {
        let fields = stamp.split(separator: ":").compactMap { Double($0) }
        guard (2...3).contains(fields.count) else { return nil }
        return fields.reduce(0) { $0 * 60 + $1 }
    }
    return text.replacingOccurrences(of: "\r\n", with: "\n").components(separatedBy: "\n\n").compactMap { block in
        let lines = block.split(separator: "\n")
        guard let i = lines.firstIndex(where: { $0.contains("-->") }) else { return nil }
        let times = lines[i].split(whereSeparator: { $0.isWhitespace })
        guard times.count >= 3, let start = seconds(times[0]), let end = seconds(times[2]) else { return nil }
        let body = lines.dropFirst(i + 1).joined(separator: "\n")
        return Cue(start: start, end: end, text: body.replacingOccurrences(of: "<[^>]+>", with: "", options: .regularExpression))
    }
}

/// A film as a stream. It has no end while the server is still making it, and the system's player would
/// show it as a broadcast, without a time bar also once it is whole. So its length comes from the plan.
private final class Film: AVURLAsset, @unchecked Sendable {
    let length: CMTime
    init(url: URL, length: CMTime) { self.length = length; super.init(url: url, options: nil) }
    override var duration: CMTime { length }
}

private final class FilmItem: AVPlayerItem {
    var length = CMTime.indefinite
    /// Where it was last told to go, until it plays there. For the main thread; the time bar seeks on others.
    var wanted: CMTime?
    /// Told when someone goes to a place that isn't made yet. The player stops at the last one that is.
    var beyond: () -> Void = {}
    var growing: Bool { super.duration.isIndefinite }
    /// How far it is made. The player leaves a growing stream's last parts out of what it can seek in, at first all of them.
    var made: CMTime { (seekableTimeRanges + loadedTimeRanges).map(\.timeRangeValue.end).max() ?? .zero }
    override var duration: CMTime { growing ? length : super.duration }
    override func seek(to time: CMTime, toleranceBefore: CMTime, toleranceAfter: CMTime, completionHandler: ((Bool) -> Void)?) {
        if growing && time > made { DispatchQueue.main.async(execute: beyond) }
        DispatchQueue.main.async { self.wanted = time }
        super.seek(to: time, toleranceBefore: toleranceBefore, toleranceAfter: toleranceAfter, completionHandler: completionHandler)
    }
}

/// The open player. `PlayerGuide` (shared Kotlin) decides when to skip, offer
/// the next episode and ask "Still watching?"; this draws it and drives AVPlayer.
private final class Watch: UIViewController, AVPlayerViewControllerDelegate, UIGestureRecognizerDelegate {
    private let origin: String
    private let session: URLSession
    private let viewing: Viewing
    private let guide: PlayerGuide
    private var plan: Plan
    private let player = AVPlayer()
    private var status: NSKeyValueObservation?
    private var timer: Timer?
    private var position: Int64 = 0
    private var reported = Date()
    private var touched = Date()
    private var pausedTicks = 0
    private var ended = false
    private var closed = false
    /// A stream is being replaced or a seek is running, so the playhead means nothing.
    private var changing = true
    /// The server doesn't have a part of the stream any more.
    private var gone = false
    /// It is asked for the stream again.
    private var asking = false
    private var holding = false
    private var caption: String?
    private var cues = [Cue]()
    private var reading: Task<Void, Never>?
    private static let nothing = Step(skipTo: nil, notice: nil, offer: nil, countdown: nil, asking: false, roll: false, end: false)
    private var shown = nothing

    private let captions = UILabel()
    private let message = UILabel()
    private let spinner = UIActivityIndicatorView(style: .large)
    private let tracks = UIButton(configuration: .gray())
    private let controls = UIStackView()
    private let skip = UIButton(configuration: .filled())
    private let card = UIStackView()
    private let count = UILabel()
    private let nextTitle = UILabel()
    private let playNow = UIButton(configuration: .filled())
    private let cancel = UIButton(configuration: .gray())

    init(origin: String, session: URLSession, plan: Plan, viewing: Viewing) {
        self.origin = origin; self.session = session; self.plan = plan; self.viewing = viewing
        guide = PlayerGuide(plan: plan)
        super.init(nibName: nil, bundle: nil)
    }
    required init?(coder: NSCoder) { fatalError("not used") }

    override func viewDidLoad() {
        super.viewDidLoad()
        // Picture-in-picture needs the playback category.
        try? AVAudioSession.sharedInstance().setCategory(.playback, mode: .moviePlayback)
        try? AVAudioSession.sharedInstance().setActive(true)
        overrideUserInterfaceStyle = .dark
        view.tintColor = UIColor(red: 0.93, green: 0.70, blue: 0.40, alpha: 1)
        let video = AVPlayerViewController()
        video.player = player
        video.delegate = self
        video.canStartPictureInPictureAutomaticallyFromInline = true
        addChild(video)
        video.view.frame = view.bounds
        video.view.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        view.addSubview(video.view)
        video.didMove(toParent: self)
        layOut()
        let touch = UILongPressGestureRecognizer(target: self, action: #selector(touchedPlayer))
        touch.minimumPressDuration = 0
        touch.cancelsTouchesInView = false
        touch.delegate = self
        view.addGestureRecognizer(touch)
        player.automaticallyWaitsToMinimizeStalling = true
        timer = Timer.scheduledTimer(withTimeInterval: 0.2, repeats: true) { [weak self] _ in self?.tick() }
        load(plan, at: plan.resumePositionMs, play: true)
        choose(caption: plan.defaultSubtitleId)
    }

    private func layOut() {
        for label in [captions, message] {
            label.numberOfLines = 0
            label.textAlignment = .center
            label.textColor = .white
            label.backgroundColor = .black.withAlphaComponent(0.75)
        }
        var gear = tracks.configuration
        gear?.image = UIImage(systemName: "captions.bubble")
        tracks.configuration = gear
        tracks.accessibilityLabel = "Audio and captions"
        tracks.showsMenuAsPrimaryAction = true
        let close = UIButton(configuration: .filled(), primaryAction: UIAction(title: "Done") { [weak self] _ in self?.finish(false) })
        controls.spacing = 8
        controls.addArrangedSubview(tracks)
        controls.addArrangedSubview(close)

        let heading = UILabel()
        heading.text = "Next episode"
        heading.textColor = .secondaryLabel
        heading.font = .preferredFont(forTextStyle: .caption1)
        nextTitle.font = .preferredFont(forTextStyle: .headline)
        nextTitle.numberOfLines = 2
        count.font = .preferredFont(forTextStyle: .subheadline)
        let actions = UIStackView(arrangedSubviews: [playNow, cancel])
        actions.spacing = 8
        actions.distribution = .fillProportionally
        card.axis = .vertical
        card.spacing = 6
        for row in [heading, nextTitle, count, actions] { card.addArrangedSubview(row) }
        card.isLayoutMarginsRelativeArrangement = true
        card.layoutMargins = UIEdgeInsets(top: 12, left: 14, bottom: 12, right: 14)
        card.backgroundColor = UIColor(red: 0.04, green: 0.05, blue: 0.08, alpha: 0.92)
        card.layer.cornerRadius = 12
        for button in [skip, playNow, close] { button.configuration?.baseForegroundColor = .black }
        skip.addAction(UIAction { [weak self] _ in
            guard let self, !self.changing else { return }
            self.apply(self.guide.skip(position: self.position))
        }, for: .touchUpInside)
        playNow.addAction(UIAction { [weak self] _ in
            guard let self, !self.changing, self.guide.playNow() else { return }
            self.roll()
        }, for: .touchUpInside)
        cancel.addAction(UIAction { [weak self] _ in self?.guide.cancel(); self?.tick() }, for: .touchUpInside)
        spinner.hidesWhenStopped = true
        spinner.isUserInteractionEnabled = false
        for part in [captions, message, spinner, controls, skip, card] {
            part.translatesAutoresizingMaskIntoConstraints = false
            view.addSubview(part)
        }
        skip.isHidden = true
        card.isHidden = true
        let safe = view.safeAreaLayoutGuide
        NSLayoutConstraint.activate([
            // Below the system player's own top row.
            controls.topAnchor.constraint(equalTo: safe.topAnchor, constant: 72),
            controls.trailingAnchor.constraint(equalTo: safe.trailingAnchor, constant: -8),
            message.topAnchor.constraint(equalTo: safe.topAnchor, constant: 124),
            message.centerXAnchor.constraint(equalTo: safe.centerXAnchor),
            message.widthAnchor.constraint(lessThanOrEqualTo: safe.widthAnchor, constant: -32),
            spinner.centerXAnchor.constraint(equalTo: view.centerXAnchor),
            spinner.centerYAnchor.constraint(equalTo: view.centerYAnchor),
            captions.centerXAnchor.constraint(equalTo: safe.centerXAnchor),
            captions.widthAnchor.constraint(lessThanOrEqualTo: safe.widthAnchor),
            captions.bottomAnchor.constraint(equalTo: safe.bottomAnchor, constant: -80),
            skip.trailingAnchor.constraint(equalTo: safe.trailingAnchor, constant: -16),
            skip.bottomAnchor.constraint(equalTo: safe.bottomAnchor, constant: -110),
            card.trailingAnchor.constraint(equalTo: safe.trailingAnchor, constant: -16),
            card.bottomAnchor.constraint(equalTo: safe.bottomAnchor, constant: -110),
            card.widthAnchor.constraint(equalToConstant: 280)])
    }

    // MARK: Streams

    /// What becomes of the last stream doesn't matter once another is on its way.
    private func forget() {
        NotificationCenter.default.removeObserver(self)
        status = nil
        gone = false
    }

    /// Replaces what plays, keeping this screen (and picture-in-picture) open.
    private func load(_ plan: Plan, at start: Int64, play: Bool) {
        self.plan = plan
        forget()
        changing = true
        ended = false
        position = start
        spinner.startAnimating()
        listTracks()
        // A download: its addresses are paths in the download folder.
        let local = plan.streamKind == "file"
        guard let url = local ? Downloads.shared.root.appendingPathComponent(plan.streamUrl) : URL(string: origin + plan.streamUrl) else { finish(true); return }
        let open = { [weak self] in
            guard let self, !self.closed, self.plan === plan else { return }
            let item: AVPlayerItem
            if local { item = AVPlayerItem(url: url) } else {
                let length = plan.durationMs.map { CMTime(value: $0.int64Value, timescale: 1000) } ?? .indefinite
                let film = FilmItem(asset: Film(url: url, length: length))
                film.length = length
                film.beyond = { [weak self] in self?.say("The rest is still being prepared.") }
                item = film
            }
            // AVPlayer follows network changes, including metered Wi-Fi hotspots.
            item.preferredPeakBitRate = 0
            item.preferredPeakBitRateForExpensiveNetworks = 1_500_000
            NotificationCenter.default.addObserver(self, selector: #selector(self.reachedEnd), name: AVPlayerItem.didPlayToEndTimeNotification, object: item)
            NotificationCenter.default.addObserver(self, selector: #selector(self.fail), name: AVPlayerItem.failedToPlayToEndTimeNotification, object: item)
            NotificationCenter.default.addObserver(self, selector: #selector(self.refused), name: AVPlayerItem.newErrorLogEntryNotification, object: item)
            self.status = item.observe(\.status) { [weak self] item, _ in
                DispatchQueue.main.async {
                    guard let self, !self.closed, self.player.currentItem === item else { return }
                    if item.status == .failed { self.fail() }
                    if item.status == .readyToPlay {
                        Task { @MainActor in
                            if local { await self.pick(item, plan) }
                            self.begin(item, at: start, play: play)
                        }
                    }
                }
            }
            if local {
                // iOS turns a file's own captions on by itself, also after they are deselected. Ours are drawn instead.
                let own = AVPlayerItemLegibleOutput()
                own.suppressesPlayerRendering = true
                item.add(own)
            }
            self.player.replaceCurrentItem(with: item)
        }
        if local { open() } else { waitFor(url, until: Date() + 120, then: open) }
    }

    /// An original can hold several sounds. ffprobe counts a file's tracks in the order AVFoundation lists them.
    @MainActor private func pick(_ item: AVPlayerItem, _ plan: Plan) async {
        let all = (try? await item.asset.load(.tracks)) ?? []
        if let index = plan.audioStreamIndex?.intValue, all.indices.contains(index), all[index].mediaType == .audio {
            for track in item.tracks where track.assetTrack?.mediaType == .audio { track.isEnabled = track.assetTrack?.trackID == all[index].trackID }
        }
    }

    /// The server answers 503 until the stream's first segments exist.
    private func waitFor(_ url: URL, until deadline: Date, then: @escaping () -> Void) {
        session.dataTask(with: url) { [weak self] _, response, _ in
            guard let self, !self.closed else { return }
            guard (response as? HTTPURLResponse)?.statusCode == 503, Date() < deadline else { then(); return }
            DispatchQueue.main.asyncAfter(deadline: .now() + 1) { self.waitFor(url, until: deadline, then: then) }
        }.resume()
    }

    /// Starts at `start`, once a stream that is still being made reaches it.
    private func begin(_ item: AVPlayerItem, at start: Int64, play: Bool) {
        guard !closed, player.currentItem === item else { return }
        if let film = item as? FilmItem, film.growing, film.made < CMTime(value: start, timescale: 1000) {
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.5) { [weak self] in self?.begin(item, at: start, play: play) }
            return
        }
        seek(to: start) { [weak self] in
            guard let self else { return }
            self.spinner.stopAnimating()
            if play { self.player.play() }
            // R21-03: the first report starts the session, only once playback begins.
            self.report()
        }
    }

    private func seek(to ms: Int64, then: @escaping () -> Void = {}) {
        changing = true
        let item = player.currentItem
        player.seek(to: CMTime(value: ms, timescale: 1000), toleranceBefore: .zero, toleranceAfter: .zero) { [weak self] _ in
            DispatchQueue.main.async {
                guard let self, !self.closed, self.player.currentItem === item else { return }
                self.changing = false
                self.position = ms
                then()
            }
        }
    }

    private func report() {
        reported = Date()
        viewing.report(position: position, stopped: false, failed: false)
    }

    private func choose(audio track: Int32) {
        guard !changing, track != plan.audioStreamIndex?.int32Value else { return }
        touched = Date()
        let start = position, playing = player.timeControlStatus != .paused
        changing = true
        player.pause()
        spinner.startAnimating()
        viewing.audio(streamIndex: track, position: start) { [weak self] plan in
            guard let self, !self.closed else { return }
            if let plan { self.load(plan, at: start, play: playing); return }
            self.changing = false
            self.spinner.stopAnimating()
            self.say("Could not change the audio track.")
            if playing { self.player.play() }
        }
    }

    private func choose(caption id: String?) {
        touched = Date()
        caption = id
        reading?.cancel()
        cues = []
        captions.text = nil
        listTracks()
        guard let path = plan.subtitles.first(where: { $0.id == id })?.url else { return }
        if plan.streamKind == "file" {
            cues = parseVTT(Downloads.shared.read(path: path) ?? "")
            return
        }
        guard path.hasPrefix("/api/v1/"), let url = URL(string: origin + path) else { return }
        // They come while the server reads the film, which can take minutes (D175).
        reading = Task { [weak self, session] in
            do {
                let (bytes, response) = try await session.bytes(from: url)
                guard (response as? HTTPURLResponse)?.statusCode == 200 else { throw URLError(.badServerResponse) }
                var one = ""
                // Leaves out the empty lines, so a caption ends where the next one's time is.
                for try await line in bytes.lines {
                    try Task.checkCancellation()
                    if line.contains("-->") { self?.cues += parseVTT(one); one = "" }
                    one += line + "\n"
                }
                self?.cues += parseVTT(one)
            } catch { if !Task.isCancelled { self?.say("Captions unavailable") } }
        }
    }

    private func listTracks() {
        var used = [String: Int]()
        func name(_ title: String) -> String {
            used[title, default: 0] += 1
            return used[title] == 1 ? title : "\(title) (\(used[title]!))"
        }
        func language(_ code: String?) -> String? { code.map { Locale.current.localizedString(forLanguageCode: $0) ?? $0 } }
        // A kept file plays the sound chosen on its page.
        let sound = plan.streamKind == "file" ? [] : plan.audioStreams ?? []
        let audio = sound.map { track in
            UIAction(title: name([language(track.language) ?? "Unknown language", track.codec?.uppercased()].compactMap { $0 }.joined(separator: " · ")),
                     state: track.streamIndex == plan.audioStreamIndex?.int32Value ? .on : .off) { [weak self] _ in self?.choose(audio: track.streamIndex) }
        }
        used = [:]
        let texts = plan.subtitles.filter { $0.url != nil && (plan.streamKind == "file" || $0.url!.hasPrefix("/api/v1/")) }
        let subtitles = [UIAction(title: "Off", state: texts.contains { $0.id == caption } ? .off : .on) { [weak self] _ in self?.choose(caption: nil) }]
            + texts.map { track in
                UIAction(title: name(track.title ?? language(track.language) ?? "Captions"), state: track.id == caption ? .on : .off) { [weak self] _ in self?.choose(caption: track.id) }
            }
        var sections = [UIMenu]()
        if audio.count > 1 { sections.append(UIMenu(title: "Audio", options: .displayInline, children: audio)) }
        if !texts.isEmpty { sections.append(UIMenu(title: "Captions", options: .displayInline, children: subtitles)) }
        tracks.menu = UIMenu(children: sections)
        tracks.isHidden = sections.isEmpty
    }

    // MARK: The playhead

    private func tick() {
        // Not while a finger is on the time bar: where to isn't known yet.
        if gone && !holding { gone = false; fail() }
        guard !closed, !changing else { return }
        let time = player.currentTime().seconds
        if time.isFinite {
            let now = max(0, Int64(time * 1000))
            if ended && now < position - 1000 { ended = false } // Moved back from the end.
            position = now
        }
        if player.timeControlStatus == .playing { (player.currentItem as? FilmItem)?.wanted = nil }
        captions.text = cues.first { $0.start <= time && time < $0.end }?.text
        let playing = player.timeControlStatus != .paused
        if playing && Date().timeIntervalSince(reported) >= 10 { report() }
        pausedTicks = playing ? 0 : pausedTicks + 1
        // Still paused a tick later, and not at the end: somebody paused it.
        if pausedTicks == 2 && !ended { guide.interaction(); report() }
        let idle = playing && !UIAccessibility.isVoiceOverRunning && Date().timeIntervalSince(touched) > 4
        if (controls.alpha == 0) != idle { UIView.animate(withDuration: 0.25) { self.controls.alpha = idle ? 0 : 1 } }
        apply(guide.step(now: Int64(ProcessInfo.processInfo.systemUptime * 1000), position: position, playing: playing && !ended, ended: ended))
    }

    private func apply(_ step: Step) {
        if step.roll { roll(); return }
        if step.end { position = guide.lastPosition(position: position, ended: true); finish(false, at: position); return }
        if let target = step.skipTo?.int64Value {
            seek(to: target)
            if let notice = step.notice { say(notice) }
        }
        guard step != shown else { return }
        let appeared = shown.countdown == nil && step.countdown != nil
        shown = step
        UIView.performWithoutAnimation {
            skip.isHidden = step.offer == nil
            skip.configuration?.title = step.offer
            view.layoutIfNeeded()
        }
        card.isHidden = step.countdown == nil
        guard let seconds = step.countdown else { return }
        nextTitle.text = guide.nextLine
        count.text = step.asking ? "Still watching?" : "Starts in \(seconds) s"
        playNow.configuration?.title = step.asking ? "Keep watching" : "Play now"
        cancel.configuration?.title = step.asking ? "Stop" : "Cancel"
        if appeared { UIAccessibility.post(notification: .layoutChanged, argument: count) }
    }

    /// Plays the film's next part, or the next episode, in this same player.
    private func roll() {
        forget()
        changing = true
        let last = guide.lastPosition(position: position, ended: ended)
        player.pause()
        skip.isHidden = true
        card.isHidden = true
        shown = Watch.nothing
        captions.text = nil
        say("Starting \(guide.nextLine)…")
        spinner.startAnimating()
        viewing.next(position: last) { [weak self] plan in
            guard let self, !self.closed else { return }
            guard let plan else {
                let alert = UIAlertController(title: nil, message: self.plan.nextPart == nil ? "The next episode could not be loaded." : "The next part could not be loaded.", preferredStyle: .alert)
                alert.addAction(UIAlertAction(title: "OK", style: .default) { _ in self.finish(false) })
                self.present(alert, animated: true)
                return
            }
            self.guide.begin(plan: plan)
            self.load(plan, at: plan.resumePositionMs, play: true)
            self.choose(caption: plan.defaultSubtitleId)
        }
    }

    private func say(_ text: String) {
        message.text = text
        DispatchQueue.main.asyncAfter(deadline: .now() + 4) { [weak self] in
            if self?.message.text == text { self?.message.text = nil }
        }
    }

    // MARK: Touches, picture-in-picture and closing

    @objc private func touchedPlayer(_ touch: UIGestureRecognizer) {
        holding = touch.state == .began || touch.state == .changed
        guard touch.state == .began else { return }
        touched = Date()
        guide.interaction()
    }
    // The card's own buttons count when they act.
    func gestureRecognizer(_ recognizer: UIGestureRecognizer, shouldReceive touch: UITouch) -> Bool {
        touch.view?.isDescendant(of: card) != true
    }
    func gestureRecognizer(_ recognizer: UIGestureRecognizer, shouldRecognizeSimultaneouslyWith other: UIGestureRecognizer) -> Bool { true }

    func playerViewControllerShouldAutomaticallyDismissAtPictureInPictureStart(_ controller: AVPlayerViewController) -> Bool { false }
    func playerViewController(_ controller: AVPlayerViewController,
                              restoreUserInterfaceForPictureInPictureStopWithCompletionHandler done: @escaping (Bool) -> Void) {
        done(true) // This screen is still open underneath.
    }

    @objc private func reachedEnd() { DispatchQueue.main.async { self.ended = true; self.tick() } }
    /// The player fails by itself at most refusals, but goes on asking for half a minute after a 404 (-12938).
    @objc private func refused(_ note: Notification) {
        guard (note.object as? AVPlayerItem)?.errorLog()?.events.last?.errorStatusCode == -12938 else { return }
        DispatchQueue.main.async { self.gone = true }
    }
    /// The stream broke off, as a converted one does after a long pause. It is asked for again (D176).
    @objc private func fail() {
        DispatchQueue.main.async { [weak self] in
            guard let self, !self.closed, !self.asking else { return }
            self.asking = true
            self.changing = true
            // The player may have stopped by itself just now. Somebody else did if it stood still before.
            let play = self.player.timeControlStatus != .paused || self.pausedTicks < 2
            self.player.pause()
            self.spinner.startAnimating()
            // The time bar goes on to where it was let go once this ends its last jump.
            self.player.currentItem?.cancelPendingSeeks()
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.2) { [weak self] in
                guard let self, !self.closed else { return }
                let start = (self.player.currentItem as? FilmItem)?.wanted.map { Int64($0.seconds * 1000) } ?? self.position
                self.viewing.again(position: start) { [weak self] plan in
                    guard let self, !self.closed else { return }
                    self.asking = false
                    if let plan { self.load(plan, at: start, play: play) } else { self.finish(true) }
                }
            }
        }
    }
    func close() { finish(false) }

    private func finish(_ failed: Bool, at last: Int64? = nil) {
        guard !closed else { return }
        closed = true
        timer?.invalidate()
        reading?.cancel()
        forget()
        player.pause()
        let time = player.currentTime().seconds
        if !changing && time.isFinite && time > 0 { position = Int64(time * 1000) }
        let end = last ?? position
        let leave = {
            self.player.replaceCurrentItem(with: nil)
            try? AVAudioSession.sharedInstance().setActive(false, options: .notifyOthersOnDeactivation)
            self.viewing.report(position: end, stopped: true, failed: failed)
        }
        if presentingViewController == nil { leave() } else { dismiss(animated: true, completion: leave) }
    }

    // The system player's own close button dismisses this screen by itself.
    override func viewDidDisappear(_ animated: Bool) {
        super.viewDidDisappear(animated)
        if presentingViewController == nil { finish(false) }
    }
}

/// The live TV screen. `LiveTv` (shared Kotlin) picks and tunes the channel and
/// keeps the session; this plays its stream and shows what is on.
private final class LiveWatch: UIViewController, LiveScreen, AVPlayerViewControllerDelegate, UIGestureRecognizerDelegate {
    private let live: LiveTv
    private let player = AVPlayer()
    private var status: NSKeyValueObservation?
    private var timer: Timer?
    private var stall = Stall()
    private var touched = Date()
    private var pausedAt: Date?
    private var state: LiveState?
    private var closed = false

    private let spinner = UIActivityIndicatorView(style: .large)
    private let controls = UIStackView()
    private let up = UIButton(configuration: .gray())
    private let down = UIButton(configuration: .gray())
    private let panel = UIStackView()
    private let name = UILabel()
    private let now = UILabel()
    private let bar = UIProgressView(progressViewStyle: .default)
    private let later = UILabel()
    private let trouble = UIStackView()
    private let reason = UILabel()
    private let another = UIButton(configuration: .gray())
    /// On a wide screen the panel is level with the system player's pause button.
    private lazy var beside = panel.trailingAnchor.constraint(lessThanOrEqualTo: view.centerXAnchor, constant: -48)

    init(live: LiveTv) {
        self.live = live
        super.init(nibName: nil, bundle: nil)
    }
    required init?(coder: NSCoder) { fatalError("not used") }

    override func viewDidLoad() {
        super.viewDidLoad()
        try? AVAudioSession.sharedInstance().setCategory(.playback, mode: .moviePlayback)
        try? AVAudioSession.sharedInstance().setActive(true)
        overrideUserInterfaceStyle = .dark
        view.tintColor = UIColor(red: 0.93, green: 0.70, blue: 0.40, alpha: 1)
        // The system's controls: pause, the last seconds of the channel, and back to live.
        let video = AVPlayerViewController()
        video.speeds = [] // Live has only one.
        video.player = player
        video.delegate = self
        video.canStartPictureInPictureAutomaticallyFromInline = true
        addChild(video)
        video.view.frame = view.bounds
        video.view.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        view.addSubview(video.view)
        video.didMove(toParent: self)
        layOut()
        let touch = UILongPressGestureRecognizer(target: self, action: #selector(touchedPlayer))
        touch.minimumPressDuration = 0
        touch.cancelsTouchesInView = false
        touch.delegate = self
        view.addGestureRecognizer(touch)
        timer = Timer.scheduledTimer(withTimeInterval: 0.5, repeats: true) { [weak self] _ in self?.tick() }
        live.start(screen: self)
    }

    override func viewWillLayoutSubviews() {
        super.viewWillLayoutSubviews()
        beside.isActive = view.bounds.width > view.bounds.height
    }

    private func layOut() {
        for (button, title, isUp) in [(down, "CH −", false), (up, "CH +", true)] {
            button.configuration?.title = title
            button.addAction(UIAction { [weak self] _ in self?.touched = Date(); self?.live.step(up: isUp) }, for: .touchUpInside)
        }
        let close = UIButton(configuration: .filled(), primaryAction: UIAction(title: "Done") { [weak self] _ in self?.finish() })
        let again = UIButton(configuration: .filled(), primaryAction: UIAction(title: "Try again") { [weak self] _ in self?.live.retry() })
        for button in [close, again] { button.configuration?.baseForegroundColor = .black }
        another.addAction(UIAction { [weak self] _ in self?.live.step(up: true) }, for: .touchUpInside)
        for button in [down, up, close] { controls.addArrangedSubview(button) }
        controls.spacing = 8

        name.font = .preferredFont(forTextStyle: .headline)
        now.font = .preferredFont(forTextStyle: .subheadline)
        later.font = .preferredFont(forTextStyle: .footnote)
        later.textColor = .secondaryLabel
        for label in [name, now, later] { label.numberOfLines = 2 }
        for row in [name, now, bar, later] { panel.addArrangedSubview(row) }
        reason.numberOfLines = 0
        reason.textAlignment = .center
        for row in [reason, again, another] { trouble.addArrangedSubview(row) }
        for (box, gap) in [(panel, 6.0), (trouble, 12.0)] {
            box.axis = .vertical
            box.spacing = gap
            box.isLayoutMarginsRelativeArrangement = true
            box.layoutMargins = UIEdgeInsets(top: 12, left: 14, bottom: 12, right: 14)
            box.backgroundColor = UIColor(red: 0.04, green: 0.05, blue: 0.08, alpha: 0.92)
            box.layer.cornerRadius = 12
        }
        panel.isUserInteractionEnabled = false
        // It covers the system player's own buttons.
        trouble.backgroundColor = trouble.backgroundColor?.withAlphaComponent(1)
        trouble.isHidden = true
        spinner.hidesWhenStopped = true
        spinner.isUserInteractionEnabled = false
        for part in [spinner, controls, panel, trouble] {
            part.translatesAutoresizingMaskIntoConstraints = false
            view.addSubview(part)
        }
        let safe = view.safeAreaLayoutGuide
        let wide = panel.widthAnchor.constraint(equalToConstant: 420)
        wide.priority = .defaultHigh
        NSLayoutConstraint.activate([
            // Below the system player's own top row.
            controls.topAnchor.constraint(equalTo: safe.topAnchor, constant: 72),
            controls.trailingAnchor.constraint(equalTo: safe.trailingAnchor, constant: -8),
            spinner.centerXAnchor.constraint(equalTo: view.centerXAnchor),
            spinner.centerYAnchor.constraint(equalTo: view.centerYAnchor),
            wide, panel.widthAnchor.constraint(lessThanOrEqualTo: safe.widthAnchor, constant: -32),
            panel.leadingAnchor.constraint(equalTo: safe.leadingAnchor, constant: 16),
            // Above the system player's own bottom row.
            panel.bottomAnchor.constraint(equalTo: safe.bottomAnchor, constant: -110),
            trouble.centerXAnchor.constraint(equalTo: safe.centerXAnchor),
            trouble.centerYAnchor.constraint(equalTo: safe.centerYAnchor),
            trouble.widthAnchor.constraint(lessThanOrEqualTo: safe.widthAnchor, constant: -32),
            trouble.widthAnchor.constraint(lessThanOrEqualToConstant: 420)])
    }

    // MARK: What `LiveTv` asks for

    func show(state: LiveState) {
        let before = self.state
        self.state = state
        if state.label != before?.label { touched = Date() }
        let channel = state.channel
        name.text = state.label
        let on = channel?.now
        now.text = on.map { LiveScreensKt.hours(programme: $0) + "\n" + $0.title }
            ?? (channel == nil ? nil : channel?.hasGuide == true ? "Nothing listed now" : "No guide information")
        later.text = channel?.next.map { "Next · \(LiveScreensKt.startTime(programme: $0)) · \($0.title)" }
        for label in [now, later] { label.isHidden = label.text == nil }
        bar.isHidden = on == nil
        up.isEnabled = channel == nil || channel?.up != nil
        down.isEnabled = channel == nil || channel?.down != nil
        if state.tuning { spinner.startAnimating() } else if state.problem != nil { spinner.stopAnimating() }
        reason.text = state.problem
        trouble.isHidden = state.problem == nil
        another.isHidden = channel?.up == nil
        another.configuration?.title = channel?.up.map { "Next channel: " + $0.label }
        if state.problem != nil && before?.problem == nil { UIAccessibility.post(notification: .screenChanged, argument: reason) }
        tick()
    }

    func open(url: String) {
        guard let url = URL(string: url) else { live.lost(); return }
        stall = Stall()
        pausedAt = nil
        let item = AVPlayerItem(url: url)
        NotificationCenter.default.removeObserver(self)
        for ending in [AVPlayerItem.didPlayToEndTimeNotification, AVPlayerItem.failedToPlayToEndTimeNotification] {
            NotificationCenter.default.addObserver(self, selector: #selector(ended), name: ending, object: item)
        }
        status = item.observe(\.status) { [weak self] item, _ in
            DispatchQueue.main.async {
                guard let self, self.player.currentItem === item, item.status == .failed else { return }
                self.live.lost()
            }
        }
        player.replaceCurrentItem(with: item)
        player.play()
    }

    func shut() {
        status = nil
        player.pause()
        player.replaceCurrentItem(with: nil)
    }

    @objc private func ended(_ note: Notification) {
        DispatchQueue.main.async { if note.object as? AVPlayerItem === self.player.currentItem { self.live.lost() } }
    }

    // MARK: The clock, touches and closing

    private func tick() {
        guard !closed else { return }
        let playing = player.timeControlStatus == .playing
        if playing {
            if spinner.isAnimating { spinner.stopAnimating(); touched = Date() }
            live.playing()
        }
        if player.currentItem != nil {
            if stall.stuck(player) { live.lost() }
            if player.timeControlStatus == .paused { pausedAt = pausedAt ?? Date() }
            else if let since = pausedAt {
                pausedAt = nil
                // The server keeps 24 seconds, and stops a channel nobody asks for.
                if Date().timeIntervalSince(since) > 20 { live.retry() }
            }
        }
        if let on = state?.channel?.now { bar.progress = on.progress(now: Int64(Date().timeIntervalSince1970 * 1000)) }
        let quiet = playing && !UIAccessibility.isVoiceOverRunning && Date().timeIntervalSince(touched) > 6
        let alpha: CGFloat = quiet ? 0 : 1
        if controls.alpha != alpha { UIView.animate(withDuration: 0.25) { self.controls.alpha = alpha } }
        let shown: CGFloat = quiet || state?.problem != nil ? 0 : 1
        if panel.alpha != shown { UIView.animate(withDuration: 0.25) { self.panel.alpha = shown } }
    }

    @objc private func touchedPlayer(_ touch: UIGestureRecognizer) { if touch.state == .began { touched = Date(); tick() } }
    func gestureRecognizer(_ recognizer: UIGestureRecognizer, shouldRecognizeSimultaneouslyWith other: UIGestureRecognizer) -> Bool { true }

    func playerViewControllerShouldAutomaticallyDismissAtPictureInPictureStart(_ controller: AVPlayerViewController) -> Bool { false }
    func playerViewController(_ controller: AVPlayerViewController,
                              restoreUserInterfaceForPictureInPictureStopWithCompletionHandler done: @escaping (Bool) -> Void) {
        done(true) // This screen is still open underneath.
    }

    private func finish() {
        guard !closed else { return }
        closed = true
        timer?.invalidate()
        NotificationCenter.default.removeObserver(self)
        live.close()
        shut()
        try? AVAudioSession.sharedInstance().setActive(false, options: .notifyOthersOnDeactivation)
        if presentingViewController != nil { dismiss(animated: true) }
    }

    // The system player's own close button dismisses this screen by itself.
    override func viewDidDisappear(_ animated: Bool) {
        super.viewDidDisappear(animated)
        if presentingViewController == nil { finish() }
    }
}

/// D120: the server's web admin inside the app. The phone's device token is
/// never an admin (D57), so this keeps the web's own session cookie, which
/// the web's Sign out ends.
private final class Admin: UIViewController, WKNavigationDelegate, WKUIDelegate, WKDownloadDelegate {
    private let origin: URL
    private let page: String
    private let closed: () -> Void
    private let web = WKWebView()
    private var address: NSKeyValueObservation?
    private var signingIn = false
    private var saved = [ObjectIdentifier: URL]()

    init(origin: URL, page: String, closed: @escaping () -> Void) {
        self.origin = origin
        self.page = page
        self.closed = closed
        super.init(nibName: nil, bundle: nil)
    }
    required init?(coder: NSCoder) { fatalError("not used") }

    override func viewDidLoad() {
        super.viewDidLoad()
        title = "Server admin"
        view.backgroundColor = .black
        navigationItem.rightBarButtonItem = UIBarButtonItem(systemItem: .done, primaryAction: UIAction { [weak self] _ in
            self?.dismiss(animated: true)
            self?.closed()
        })
        navigationItem.leftBarButtonItem = UIBarButtonItem(systemItem: .refresh, primaryAction: UIAction { [weak self] _ in
            guard let self else { return }
            if self.web.url == nil { self.open() } else { self.web.reload() }
        })
        web.navigationDelegate = self
        web.uiDelegate = self
        web.allowsBackForwardNavigationGestures = true
        web.translatesAutoresizingMaskIntoConstraints = false
        view.addSubview(web)
        let safe = view.safeAreaLayoutGuide
        NSLayoutConstraint.activate([web.topAnchor.constraint(equalTo: safe.topAnchor),
            web.leadingAnchor.constraint(equalTo: safe.leadingAnchor), web.trailingAnchor.constraint(equalTo: safe.trailingAnchor),
            web.bottomAnchor.constraint(equalTo: view.bottomAnchor)])
        // The web signs in, asks for a profile and then opens Home.
        address = web.observe(\.url) { [weak self] web, _ in
            guard let self, let path = web.url?.path else { return }
            if path == "/login" || path == "/profiles" { self.signingIn = true }
            else if path == "/" && self.signingIn { self.signingIn = false; self.open() }
        }
        open()
    }

    private func open() {
        // As a whole address: a page may carry a query.
        if let url = URL(string: "/" + page, relativeTo: origin) { web.load(URLRequest(url: url)) }
    }

    private func tell(_ message: String) {
        let alert = UIAlertController(title: nil, message: message, preferredStyle: .alert)
        alert.addAction(UIAlertAction(title: "OK", style: .default))
        present(alert, animated: true)
    }

    private func ours(_ url: URL?) -> Bool {
        url?.scheme == origin.scheme && url?.host == origin.host && url?.port == origin.port
    }

    func webView(_ webView: WKWebView, decidePolicyFor action: WKNavigationAction,
                 decisionHandler: @escaping (WKNavigationActionPolicy) -> Void) {
        if action.shouldPerformDownload && ours(action.request.url) { decisionHandler(.download); return }
        if action.targetFrame?.isMainFrame != false && !ours(action.request.url) {
            if let url = action.request.url, ["http", "https"].contains(url.scheme) { UIApplication.shared.open(url) }
            decisionHandler(.cancel); return
        }
        decisionHandler(.allow)
    }

    func webView(_ webView: WKWebView, didFailProvisionalNavigation navigation: WKNavigation!, withError error: Error) {
        // -999: replaced by a newer load. 102: the load became a download.
        if ![NSURLErrorCancelled, 102].contains((error as NSError).code) {
            tell("Could not reach Parlour. Check the connection and refresh.")
        }
    }

    // Links that ask for a new window open in this one.
    func webView(_ webView: WKWebView, createWebViewWith configuration: WKWebViewConfiguration,
                 for action: WKNavigationAction, windowFeatures: WKWindowFeatures) -> WKWebView? {
        webView.load(action.request)
        return nil
    }

    // Without this, every confirm() on the admin pages answers no.
    func webView(_ webView: WKWebView, runJavaScriptConfirmPanelWithMessage message: String,
                 initiatedByFrame frame: WKFrameInfo, completionHandler: @escaping (Bool) -> Void) {
        let alert = UIAlertController(title: nil, message: message, preferredStyle: .alert)
        alert.addAction(UIAlertAction(title: "Cancel", style: .cancel) { _ in completionHandler(false) })
        alert.addAction(UIAlertAction(title: "OK", style: .default) { _ in completionHandler(true) })
        present(alert, animated: true)
    }

    func webView(_ webView: WKWebView, navigationAction: WKNavigationAction, didBecome download: WKDownload) {
        download.delegate = self
    }

    func download(_ download: WKDownload, decideDestinationUsing response: URLResponse,
                  suggestedFilename: String, completionHandler: @escaping (URL?) -> Void) {
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        guard (response as? HTTPURLResponse)?.statusCode == 200,
              (try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)) != nil else {
            completionHandler(nil); tell("Could not download the file."); return
        }
        let file = folder.appendingPathComponent(suggestedFilename)
        saved[ObjectIdentifier(download)] = file
        completionHandler(file)
    }

    func downloadDidFinish(_ download: WKDownload) {
        guard let file = saved.removeValue(forKey: ObjectIdentifier(download)) else { return }
        let share = UIActivityViewController(activityItems: [file], applicationActivities: nil)
        share.completionWithItemsHandler = { _, _, _, _ in try? FileManager.default.removeItem(at: file.deletingLastPathComponent()) }
        share.popoverPresentationController?.barButtonItem = navigationItem.rightBarButtonItem
        present(share, animated: true)
    }

    func download(_ download: WKDownload, didFailWithError error: Error, resumeData: Data?) {
        guard let file = saved.removeValue(forKey: ObjectIdentifier(download)) else { return }
        try? FileManager.default.removeItem(at: file.deletingLastPathComponent())
        tell("The download stopped. Try again.")
    }
}

// Keep the Objective-C name in sync with the scene manifest in Info.plist.
@objc(PhoneScene) final class PhoneScene: UIResponder, UIWindowSceneDelegate {
    var window: UIWindow?
    private let connection = Connection()
    func scene(_ scene: UIScene, willConnectTo session: UISceneSession, options: UIScene.ConnectionOptions) {
        guard let scene = scene as? UIWindowScene else { return }
        let window = UIWindow(windowScene: scene)
        window.rootViewController = PhoneControllerKt.phoneController(transport: connection)
        connection.root = window.rootViewController
        self.window = window
        window.makeKeyAndVisible()
    }
}

@main
final class App: UIResponder, UIApplicationDelegate {
    func application(_ application: UIApplication, handleEventsForBackgroundURLSession identifier: String,
                     completionHandler: @escaping () -> Void) {
        Downloads.shared.finished = completionHandler
    }
}
