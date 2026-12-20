import AVFoundation
import CarPlay
import MediaPlayer
import ParlourSpike
import UIKit

final class Narration: NSObject, Audio {
    private let player = AVPlayer(url: Bundle.main.url(forResource: "sample", withExtension: "wav")!)

    override init() {
        super.init()
        let commands = MPRemoteCommandCenter.shared()
        commands.playCommand.addTarget { [weak self] _ in self?.play(); return .success }
        commands.pauseCommand.addTarget { [weak self] _ in self?.pause(); return .success }
    }

    func position() -> Double {
        let seconds = player.currentTime().seconds
        return seconds.isFinite ? seconds : 0
    }

    func playing() -> Bool { player.rate != 0 }

    func play() {
        do {
            let session = AVAudioSession.sharedInstance()
            try session.setCategory(.playback, mode: .spokenAudio)
            try session.setActive(true)
            if position() >= 60 { seek(seconds: 0) }
            player.play()
            publish()
        } catch { print("Audio session unavailable: \(error)") }
    }

    func pause() { player.pause(); publish() }
    func seek(seconds: Double) {
        player.seek(to: CMTime(seconds: seconds, preferredTimescale: 600)) { [weak self] _ in self?.publish() }
    }

    private func publish() {
        MPNowPlayingInfoCenter.default().nowPlayingInfo = [
            MPMediaItemPropertyTitle: "North Channel",
            MPMediaItemPropertyPlaybackDuration: 60,
            MPNowPlayingInfoPropertyElapsedPlaybackTime: position(),
            MPNowPlayingInfoPropertyPlaybackRate: player.rate
        ]
    }
}

@main
final class App: UIResponder, UIApplicationDelegate {
    let narration = Narration()
}

@objc(PhoneScene) final class PhoneScene: UIResponder, UIWindowSceneDelegate {
    var window: UIWindow?
    func scene(_ scene: UIScene, willConnectTo session: UISceneSession, options: UIScene.ConnectionOptions) {
        guard let scene = scene as? UIWindowScene, let app = UIApplication.shared.delegate as? App else { return }
        let window = UIWindow(windowScene: scene)
        window.rootViewController = EntryKt.playerController(audio: app.narration)
        self.window = window
        window.makeKeyAndVisible()
    }
}

@objc(CarScene) final class CarScene: UIResponder, CPTemplateApplicationSceneDelegate {
    func templateApplicationScene(_ scene: CPTemplateApplicationScene, didConnect interfaceController: CPInterfaceController) {
        let book = CPListItem(text: "North Channel", detailText: "M. Reid")
        book.handler = { [weak interfaceController] _, finish in
            (UIApplication.shared.delegate as? App)?.narration.play()
            interfaceController?.pushTemplate(CPNowPlayingTemplate.shared, animated: true, completion: nil)
            finish()
        }
        let shelf = CPListTemplate(title: "Audiobooks", sections: [CPListSection(items: [book])])
        interfaceController.setRootTemplate(shelf, animated: false, completion: nil)
    }
}
