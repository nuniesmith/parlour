import UIKit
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

    func send(origin: String, path: String, body: String?, token: String?,
              done: @escaping (String?, String?) -> Void) {
        guard let url = URL(string: origin), url.scheme?.lowercased() == "https",
              let host = url.host, !host.isEmpty, url.user == nil, url.password == nil,
              url.query == nil, url.fragment == nil, url.path.isEmpty || url.path == "/" else {
            done(nil, "Enter an HTTPS address without a path.")
            return
        }
        var request = URLRequest(url: url.appendingPathComponent("api/v1/" + path), timeoutInterval: 20)
        if let body {
            request.httpMethod = "POST"
            request.httpBody = Data(body.utf8)
            request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        }
        if let token { request.setValue("Bearer " + token, forHTTPHeaderField: "Authorization") }
        session.dataTask(with: request) { data, response, _ in
            switch (response as? HTTPURLResponse)?.statusCode ?? 0 {
            case 200...299:
                done(String(decoding: data ?? Data(), as: UTF8.self), nil)
            case 401: done(nil, "Check your username, password or profile PIN.")
            case 429: done(nil, "Too many attempts. Wait before retrying.")
            default: done(nil, "Could not reach Parlour. Check the address and connection.")
            }
        }.resume()
    }
}

@main
final class App: UIResponder, UIApplicationDelegate {
    var window: UIWindow?
    func application(_ application: UIApplication, didFinishLaunchingWithOptions options: [UIApplication.LaunchOptionsKey: Any]?) -> Bool {
        let window = UIWindow(frame: UIScreen.main.bounds)
        window.rootViewController = PhoneControllerKt.phoneController(transport: Connection())
        self.window = window
        window.makeKeyAndVisible()
        return true
    }
}
