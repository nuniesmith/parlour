import UIKit
import AVKit
import Security
import WebKit
import MediaPlayer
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
    weak var root: UIViewController?
    private weak var watching: Watch?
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

    func speaker() -> Speaker { narration }

    /// D120: the web UI's own pages for admins, signed in separately.
    func admin(origin: String, page: String) {
        guard let root, let url = URL(string: origin) else { return }
        let screen = UINavigationController(rootViewController: Admin(origin: url, page: page))
        screen.modalPresentationStyle = .fullScreen
        screen.overrideUserInterfaceStyle = .dark
        root.present(screen, animated: true)
    }

    /// Posters on TMDB (D125). Never sends the sign-in.
    func picture(address: String, done: @escaping (String?) -> Void) {
        guard let url = URL(string: address), url.scheme == "https" else { done(nil); return }
        session.dataTask(with: URLRequest(url: url, timeoutInterval: 20)) { data, response, _ in
            done((response as? HTTPURLResponse)?.statusCode == 200 ? data?.base64EncodedString() : nil)
        }.resume()
    }

    /// R21-04: an admin stopped the session; close the player as if Done.
    func close() { watching?.close() }

    func send(origin: String, path: String, method: String, body: String?, token: String?,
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
        var request = URLRequest(url: endpoint.absoluteURL, timeoutInterval: 20)
        request.httpMethod = method
        if let body {
            request.httpBody = Data(body.utf8)
            request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        }
        if let token { request.setValue("Bearer " + token, forHTTPHeaderField: "Authorization") }
        session.dataTask(with: request) { data, response, _ in
            let status = (response as? HTTPURLResponse)?.statusCode ?? 0
            switch status {
            case 200...299:
                if path.contains("/artwork") {
                    done(data?.base64EncodedString(), nil)
                    return
                }
                done(String(decoding: data ?? Data(), as: UTF8.self), nil)
            case 401: done(nil, "Check your username, password or profile PIN.")
            case 429: done(nil, "Too many attempts. Wait before retrying.")
            // R21-04: keep in sync with STOPPED_BY_ADMIN in PhoneController.kt.
            case 409 where path == "playback/progress": done(nil, "stopped-by-admin")
            case 503 where method == "HEAD": done(nil, "not-ready") // NOT_READY there.
            // The server says which limit was reached, or what is not set up (D125).
            case 400...599 where status != 500 && (path.hasPrefix("requests") || path.hasPrefix("discover/")):
                done(nil, reason(data) ?? "Could not reach Parlour. Check the address and connection.")
            // Before signing in, these more likely mean the wrong address.
            case 400 where token != nil: done(nil, "The server did not accept that.")
            case 409 where path.hasPrefix("profiles/"): done(nil, "You already have a profile with that name.")
            case 404 where token != nil: done(nil, "That is no longer on the server.")
            case 409 where token != nil: done(nil, "That changed somewhere else. Check it and try again.")
            default: done(nil, "Could not reach Parlour. Check the address and connection.")
            }
        }.resume()
    }
}

/// The message in one of the server's error answers.
private func reason(_ data: Data?) -> String? {
    let answer = data.flatMap { try? JSONSerialization.jsonObject(with: $0) } as? [String: Any]
    return (answer?["error"] as? [String: Any])?["message"] as? String
}

/// Plays audiobooks and podcasts, one file at a time, with the lock screen's controls.
/// `BookPlayer` (shared Kotlin) decides what plays and keeps the place.
private final class Narration: NSObject, Speaker {
    private let player = AVPlayer()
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

    override init() {
        super.init()
        player.automaticallyWaitsToMinimizeStalling = true
        watches.append(player.observe(\.timeControlStatus) { [weak self] player, _ in
            DispatchQueue.main.async { self?.changed() }
        })
        let center = NotificationCenter.default
        center.addObserver(self, selector: #selector(interruption), name: AVAudioSession.interruptionNotification, object: nil)
        center.addObserver(self, selector: #selector(finished), name: AVPlayerItem.didPlayToEndTimeNotification, object: nil)
        center.addObserver(self, selector: #selector(broke), name: AVPlayerItem.failedToPlayToEndTimeNotification, object: nil)
    }

    private func changed() {
        let playing = player.timeControlStatus != .paused
        if !playing {
            // Time to save the place before iOS suspends a locked phone's app.
            var task = UIBackgroundTaskIdentifier.invalid
            let end = { UIApplication.shared.endBackgroundTask(task); task = .invalid }
            task = UIApplication.shared.beginBackgroundTask(expirationHandler: end)
            DispatchQueue.main.asyncAfter(deadline: .now() + 10) { if task != .invalid { end() } }
        }
        events?.playing(now: playing)
    }

    func listen(events: SpeakerEvents?, back: Int32) { self.events = events; self.back = Int(back) }

    func load(url: String, position: Int64, play: Bool, speed: Double) {
        guard let url = URL(string: url) else { events?.failed(); return }
        opening?.cancel()
        opening = nil
        self.speed = Float(speed)
        ready = false
        wanted = false
        target = position
        player.replaceCurrentItem(with: nil)
        if play { self.play(speed: speed) }
        guard url.path.contains("/podcast-episodes/"), url.lastPathComponent == "stream" else { open(url, at: position); return }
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
            self?.open(target?.url ?? url, at: position)
        }
        opening = task
        task.resume()
    }

    private func open(_ url: URL, at position: Int64) {
        opening = nil
        let item = AVPlayerItem(url: url)
        item.audioTimePitchAlgorithm = .timeDomain
        status = item.observe(\.status) { [weak self] item, _ in
            DispatchQueue.main.async {
                guard let self, self.player.currentItem === item, !self.ready else { return }
                if item.status == .failed { self.events?.failed() }
                if item.status == .readyToPlay { self.ready = true; self.seek(position: self.target ?? position) }
            }
        }
        player.replaceCurrentItem(with: item)
    }

    func play(speed: Double) {
        self.speed = Float(speed)
        wanted = true
        takeCommands()
        do {
            try AVAudioSession.sharedInstance().setCategory(.playback, mode: .spokenAudio, policy: .longFormAudio)
            try AVAudioSession.sharedInstance().setActive(true)
        } catch { events?.failed(); return }
        if target == nil { go() }
    }

    private func go() {
        player.defaultRate = speed
        player.rate = speed
    }

    func pause() { wanted = false; player.pause() }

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

    func cover(data: String) {
        guard let bytes = Data(base64Encoded: data), let image = UIImage(data: bytes) else { return }
        artwork = MPMediaItemArtwork(boundsSize: image.size) { _ in image }
        MPNowPlayingInfoCenter.default().nowPlayingInfo?[MPMediaItemPropertyArtwork] = artwork
    }

    func close() {
        yield()
        opening?.cancel()
        opening = nil
        status = nil
        target = nil
        artwork = nil
        player.replaceCurrentItem(with: nil)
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
        center.skipBackwardCommand.preferredIntervals = [NSNumber(value: back)]
        center.skipForwardCommand.preferredIntervals = [30]
        func on(_ command: MPRemoteCommand, _ act: @escaping (SpeakerEvents, MPRemoteCommandEvent) -> Void) {
            commands.append((command, command.addTarget { [weak self] event in
                guard let events = self?.events else { return .commandFailed }
                act(events, event)
                return .success
            }))
        }
        on(center.playCommand) { events, _ in events.remotePlay() }
        on(center.pauseCommand) { events, _ in events.remotePause() }
        on(center.togglePlayPauseCommand) { [weak self] events, _ in
            if self?.player.timeControlStatus == .paused { events.remotePlay() } else { events.remotePause() }
        }
        on(center.skipBackwardCommand) { [weak self] events, _ in events.remoteSkip(seconds: -Int32(self?.back ?? 30)) }
        on(center.skipForwardCommand) { events, _ in events.remoteSkip(seconds: 30) }
        on(center.changePlaybackPositionCommand) { events, event in
            guard let event = event as? MPChangePlaybackPositionCommandEvent else { return }
            events.remoteSeek(position: Int64(event.positionTime * 1000))
        }
    }

    @objc private func finished(_ note: Notification) {
        DispatchQueue.main.async { if note.object as? AVPlayerItem === self.player.currentItem { self.events?.ended() } }
    }

    @objc private func broke(_ note: Notification) {
        DispatchQueue.main.async { if note.object as? AVPlayerItem === self.player.currentItem { self.events?.failed() } }
    }

    /// A call or an alarm. iOS pauses the player itself; go on after it if iOS says so.
    @objc private func interruption(_ note: Notification) {
        let kind = (note.userInfo?[AVAudioSessionInterruptionTypeKey] as? UInt).flatMap(AVAudioSession.InterruptionType.init)
        let options = AVAudioSession.InterruptionOptions(rawValue: note.userInfo?[AVAudioSessionInterruptionOptionKey] as? UInt ?? 0)
        DispatchQueue.main.async {
            if kind == .began { self.interrupted = self.wanted }
            else if self.interrupted {
                self.interrupted = false
                if options.contains(.shouldResume) { self.events?.remotePlay() }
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
    private var caption: String?
    private var cues = [Cue]()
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

    /// Replaces what plays, keeping this screen (and picture-in-picture) open.
    private func load(_ plan: Plan, at start: Int64, play: Bool) {
        self.plan = plan
        changing = true
        ended = false
        position = start
        spinner.startAnimating()
        listTracks()
        guard let url = URL(string: origin + plan.streamUrl) else { finish(true); return }
        waitFor(url, until: Date() + 120) { [weak self] in
            guard let self, !self.closed, self.plan === plan else { return }
            let item = AVPlayerItem(url: url)
            // AVPlayer follows network changes, including metered Wi-Fi hotspots.
            item.preferredPeakBitRate = 0
            item.preferredPeakBitRateForExpensiveNetworks = 1_500_000
            NotificationCenter.default.removeObserver(self)
            NotificationCenter.default.addObserver(self, selector: #selector(self.reachedEnd), name: AVPlayerItem.didPlayToEndTimeNotification, object: item)
            NotificationCenter.default.addObserver(self, selector: #selector(self.fail), name: AVPlayerItem.failedToPlayToEndTimeNotification, object: item)
            self.status = item.observe(\.status) { [weak self] item, _ in
                DispatchQueue.main.async {
                    guard let self, !self.closed, self.player.currentItem === item else { return }
                    if item.status == .failed { self.fail() }
                    if item.status == .readyToPlay { self.begin(item, at: start, play: play) }
                }
            }
            self.player.replaceCurrentItem(with: item)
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
        let made = item.seekableTimeRanges.last?.timeRangeValue.end.seconds ?? 0
        if item.duration.isIndefinite && made * 1000 < Double(start) {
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
        cues = []
        captions.text = nil
        listTracks()
        guard let path = plan.subtitles.first(where: { $0.id == id })?.url, path.hasPrefix("/api/v1/"),
              let url = URL(string: origin + path) else { return }
        session.dataTask(with: url) { [weak self] data, response, _ in
            guard let self, self.caption == id else { return }
            guard (response as? HTTPURLResponse)?.statusCode == 200, let data else {
                self.say("Captions unavailable"); return
            }
            self.cues = parseVTT(String(decoding: data, as: UTF8.self))
        }.resume()
    }

    private func listTracks() {
        var used = [String: Int]()
        func name(_ title: String) -> String {
            used[title, default: 0] += 1
            return used[title] == 1 ? title : "\(title) (\(used[title]!))"
        }
        func language(_ code: String?) -> String? { code.map { Locale.current.localizedString(forLanguageCode: $0) ?? $0 } }
        let sound = plan.audioStreams ?? []
        let audio = sound.map { track in
            UIAction(title: name([language(track.language) ?? "Unknown language", track.codec?.uppercased()].compactMap { $0 }.joined(separator: " · ")),
                     state: track.streamIndex == plan.audioStreamIndex?.int32Value ? .on : .off) { [weak self] _ in self?.choose(audio: track.streamIndex) }
        }
        used = [:]
        let texts = plan.subtitles.filter { $0.url?.hasPrefix("/api/v1/") == true }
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
        guard !closed, !changing else { return }
        let time = player.currentTime().seconds
        if time.isFinite {
            let now = max(0, Int64(time * 1000))
            if ended && now < position - 1000 { ended = false } // Moved back from the end.
            position = now
        }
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

    /// Plays the next episode in this same player.
    private func roll() {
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
                let alert = UIAlertController(title: nil, message: "The next episode could not be loaded.", preferredStyle: .alert)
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
    @objc private func fail() { DispatchQueue.main.async { self.finish(true) } }
    func close() { finish(false) }

    private func finish(_ failed: Bool, at last: Int64? = nil) {
        guard !closed else { return }
        closed = true
        timer?.invalidate()
        status = nil
        NotificationCenter.default.removeObserver(self)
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

/// D120: the server's web admin inside the app. The phone's device token is
/// never an admin (D57), so this keeps the web's own session cookie, which
/// the web's Sign out ends.
private final class Admin: UIViewController, WKNavigationDelegate, WKUIDelegate, WKDownloadDelegate {
    private let origin: URL
    private let page: String
    private let web = WKWebView()
    private var address: NSKeyValueObservation?
    private var signingIn = false
    private var saved = [ObjectIdentifier: URL]()

    init(origin: URL, page: String) {
        self.origin = origin
        self.page = page
        super.init(nibName: nil, bundle: nil)
    }
    required init?(coder: NSCoder) { fatalError("not used") }

    override func viewDidLoad() {
        super.viewDidLoad()
        title = "Server admin"
        view.backgroundColor = .black
        navigationItem.rightBarButtonItem = UIBarButtonItem(systemItem: .done, primaryAction: UIAction { [weak self] _ in
            self?.dismiss(animated: true)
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

    private func open() { web.load(URLRequest(url: origin.appendingPathComponent(page))) }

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
final class App: UIResponder, UIApplicationDelegate {}
