import UIKit
import AVKit
import Security
import WebKit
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

    func play(origin: String, plan: Plan, report: @escaping (KotlinLong, KotlinBoolean, KotlinBoolean) -> Void) {
        guard let root, let url = URL(string: origin + plan.streamUrl) else {
            report(.init(value: plan.resumePositionMs), .init(value: true), .init(value: true)); return
        }
        let screen = Watch()
        watching = screen
        screen.modalPresentationStyle = .fullScreen
        screen.report = { ms, stopped, failed in
            report(.init(value: ms), .init(value: stopped), .init(value: failed))
        }
        func start(_ path: String?) {
            root.present(screen, animated: true) {
                screen.start(url, resume: plan.resumePositionMs)
                guard let path, let source = URL(string: origin + path) else { return }
                self.session.dataTask(with: source) { [weak screen] data, response, _ in
                    guard (response as? HTTPURLResponse)?.statusCode == 200, let data else {
                        screen?.label.text = "Captions unavailable"; return
                    }
                    screen?.cues = parseVTT(String(decoding: data, as: UTF8.self))
                }.resume()
            }
        }
        let tracks = plan.subtitles.filter { $0.url?.hasPrefix("/api/v1/") == true }
        guard !tracks.isEmpty else { start(nil); return }
        let menu = UIAlertController(title: "Subtitles", message: nil, preferredStyle: .alert)
        for track in tracks {
            let action = UIAlertAction(title: track.title ?? track.language ?? track.id, style: .default) { _ in start(track.url) }
            menu.addAction(action)
            if track.id == plan.defaultSubtitleId { menu.preferredAction = action }
        }
        menu.addAction(UIAlertAction(title: "Off", style: .default) { _ in start(nil) })
        menu.addAction(UIAlertAction(title: "Cancel", style: .cancel) { _ in
            report(.init(value: plan.resumePositionMs), .init(value: true), .init(value: false))
        })
        root.present(menu, animated: true)
    }

    /// D120: the web UI's own admin pages, signed in separately.
    func admin(origin: String) {
        guard let root, let url = URL(string: origin) else { return }
        let screen = UINavigationController(rootViewController: Admin(origin: url))
        screen.modalPresentationStyle = .fullScreen
        screen.overrideUserInterfaceStyle = .dark
        root.present(screen, animated: true)
    }

    /// R21-04: an admin stopped the session; close the player as if Done.
    func close() { watching?.close() }

    func send(origin: String, path: String, body: String?, token: String?,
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
        if let body {
            request.httpMethod = "POST"
            request.httpBody = Data(body.utf8)
            request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        }
        if let token { request.setValue("Bearer " + token, forHTTPHeaderField: "Authorization") }
        session.dataTask(with: request) { data, response, _ in
            switch (response as? HTTPURLResponse)?.statusCode ?? 0 {
            case 200...299:
                if path.contains("/artwork/poster?") {
                    done(data?.base64EncodedString(), nil)
                    return
                }
                done(String(decoding: data ?? Data(), as: UTF8.self), nil)
            case 401: done(nil, "Check your username, password or profile PIN.")
            case 429: done(nil, "Too many attempts. Wait before retrying.")
            // R21-04: keep in sync with STOPPED_BY_ADMIN in PhoneController.kt.
            case 409 where path == "playback/progress": done(nil, "stopped-by-admin")
            default: done(nil, "Could not reach Parlour. Check the address and connection.")
            }
        }.resume()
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

private final class Watch: UIViewController {
    let label = UILabel()
    var cues = [Cue]()
    var report: ((Int64, Bool, Bool) -> Void)?
    private let player = AVPlayer()
    private var observation: NSKeyValueObservation?
    private var clock: Any?
    private var position: Int64 = 0
    private var last = Date()

    func start(_ url: URL, resume: Int64) {
        let video = AVPlayerViewController()
        video.player = player
        video.allowsPictureInPicturePlayback = false
        addChild(video)
        video.view.frame = view.bounds
        video.view.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        view.addSubview(video.view)
        video.didMove(toParent: self)
        label.numberOfLines = 0
        label.textAlignment = .center
        label.textColor = .white
        label.backgroundColor = .black.withAlphaComponent(0.75)
        let close = UIButton(type: .system)
        close.configuration = .filled()
        close.configuration?.title = "Done"
        close.addTarget(self, action: #selector(done), for: .touchUpInside)
        for control in [label, close] { control.translatesAutoresizingMaskIntoConstraints = false; view.addSubview(control) }
        let safe = view.safeAreaLayoutGuide
        NSLayoutConstraint.activate([close.topAnchor.constraint(equalTo: safe.topAnchor, constant: 8),
            close.trailingAnchor.constraint(equalTo: safe.trailingAnchor, constant: -8),
            label.centerXAnchor.constraint(equalTo: safe.centerXAnchor), label.widthAnchor.constraint(lessThanOrEqualTo: safe.widthAnchor),
            label.bottomAnchor.constraint(equalTo: safe.bottomAnchor, constant: -80)])
        position = resume
        let item = AVPlayerItem(url: url)
        // AVPlayer follows network changes, including metered Wi-Fi hotspots.
        item.preferredPeakBitRate = 0
        item.preferredPeakBitRateForExpensiveNetworks = 1_500_000
        player.automaticallyWaitsToMinimizeStalling = true
        NotificationCenter.default.addObserver(self, selector: #selector(done), name: AVPlayerItem.didPlayToEndTimeNotification, object: item)
        NotificationCenter.default.addObserver(self, selector: #selector(fail), name: AVPlayerItem.failedToPlayToEndTimeNotification, object: item)
        observation = item.observe(\.status) { [weak self] item, _ in
            DispatchQueue.main.async {
                guard let self, self.report != nil else { return }
                if item.status == .failed { self.fail(); return }
                guard item.status == .readyToPlay else { return }
                self.player.seek(to: CMTime(value: resume, timescale: 1000), toleranceBefore: .zero, toleranceAfter: .zero)
                self.player.play()
                // R21-03: the first report starts the session, only once playback begins.
                self.last = Date(); self.report?(resume, false, false)
                self.clock = self.player.addPeriodicTimeObserver(forInterval: CMTime(value: 1, timescale: 5), queue: .main) { [weak self] time in
                    guard let self, time.seconds.isFinite else { return }
                    self.position = max(0, Int64(time.seconds * 1000))
                    if !self.cues.isEmpty { self.label.text = self.cues.first { $0.start <= time.seconds && time.seconds < $0.end }?.text }
                    if Date().timeIntervalSince(self.last) >= 10 {
                        self.last = Date(); self.report?(self.position, false, false)
                    }
                }
            }
        }
        player.replaceCurrentItem(with: item)
    }

    @objc private func done() { finish(false) }
    func close() { finish(false) }
    @objc private func fail() { finish(true) }
    private func finish(_ failed: Bool) {
        guard let callback = report else { return }
        report = nil; observation = nil
        player.pause()
        if let clock { player.removeTimeObserver(clock) }
        let time = player.currentTime().seconds
        if time.isFinite && time > 0 { position = Int64(time * 1000) }
        dismiss(animated: true) { callback(self.position, true, failed) }
    }
}

/// D120: the server's web admin inside the app. The phone's device token is
/// never an admin (D57), so this keeps the web's own session cookie, which
/// the web's Sign out ends.
private final class Admin: UIViewController, WKNavigationDelegate, WKUIDelegate, WKDownloadDelegate {
    private let origin: URL
    private let web = WKWebView()
    private var address: NSKeyValueObservation?
    private var signingIn = false
    private var saved = [ObjectIdentifier: URL]()

    init(origin: URL) {
        self.origin = origin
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

    private func open() { web.load(URLRequest(url: origin.appendingPathComponent("admin"))) }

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
