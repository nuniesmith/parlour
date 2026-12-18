import AVFoundation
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
    var window: UIWindow?
    let narration = Narration()
    func application(_ application: UIApplication, didFinishLaunchingWithOptions options: [UIApplication.LaunchOptionsKey: Any]?) -> Bool {
        let window = UIWindow(frame: UIScreen.main.bounds)
        window.rootViewController = EntryKt.playerController(audio: narration)
        self.window = window
        window.makeKeyAndVisible()
        return true
    }
}
