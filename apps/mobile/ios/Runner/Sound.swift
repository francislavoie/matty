import AVFoundation
import Flutter

/// Plays the audio file lib/audio.dart asks for, one at a time.
final class Sound {
  private var player: AVAudioPlayer?

  func connect(_ messenger: FlutterBinaryMessenger) {
    let channel = FlutterMethodChannel(name: "matty/sound", binaryMessenger: messenger)
    channel.setMethodCallHandler { [weak self] call, answer in
      answer(self?.handle(call.method, call.arguments as? [String: Any] ?? [:]))
    }
  }

  private func handle(_ method: String, _ arguments: [String: Any]) -> Any? {
    let at = (arguments["at"] as? Int).map { Double($0) / 1000 }
    switch method {
    case "open":
      // How long it is, or nothing when the iPhone cannot play it.
      let file = URL(fileURLWithPath: arguments["path"] as? String ?? "")
      player = try? AVAudioPlayer(contentsOf: file)
      return player.map { Int($0.duration * 1000) }
    case "play":
      if let at { player?.currentTime = at }
      // It sounds with the ringer off too, as music does.
      try? AVAudioSession.sharedInstance().setCategory(.playback)
      return player?.play() ?? false
    case "seek":
      if let at { player?.currentTime = at }
    case "pause":
      player?.pause()
      // What else was playing goes on.
      try? AVAudioSession.sharedInstance().setActive(false, options: .notifyOthersOnDeactivation)
    case "at":
      // Nothing once it stopped: at its end, or for a call.
      return player.flatMap { $0.isPlaying ? Int($0.currentTime * 1000) : nil }
    default:
      break
    }
    return nil
  }
}
