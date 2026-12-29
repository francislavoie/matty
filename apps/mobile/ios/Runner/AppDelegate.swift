import Flutter
import UIKit

@main
@objc class AppDelegate: FlutterAppDelegate, FlutterImplicitEngineDelegate {
  private let notifications = Notifications()
  private let shareIn = ShareIn()
  private let guardian = Guard()
  private let sound = Sound()

  override func application(
    _ application: UIApplication,
    didFinishLaunchingWithOptions launchOptions: [UIApplication.LaunchOptionsKey: Any]?
  ) -> Bool {
    // Before this returns, or the notification that opened the app is lost.
    UNUserNotificationCenter.current().delegate = notifications
    // Messages stay out of backups of the phone, as on Android.
    if var data = try? FileManager.default.url(
      for: .applicationSupportDirectory, in: .userDomainMask, appropriateFor: nil, create: true)
    {
      var values = URLResourceValues()
      values.isExcludedFromBackup = true
      try? data.setResourceValues(values)
    }
    return super.application(application, didFinishLaunchingWithOptions: launchOptions)
  }

  func didInitializeImplicitFlutterEngine(_ engineBridge: FlutterImplicitEngineBridge) {
    GeneratedPluginRegistrant.register(with: engineBridge.pluginRegistry)
    if let registrar = engineBridge.pluginRegistry.registrar(forPlugin: "Notifications") {
      notifications.connect(registrar.messenger())
    }
    if let registrar = engineBridge.pluginRegistry.registrar(forPlugin: "ShareIn") {
      shareIn.connect(registrar.messenger())
    }
    if let registrar = engineBridge.pluginRegistry.registrar(forPlugin: "Guard") {
      guardian.connect(registrar.messenger())
      sound.connect(registrar.messenger())
    }
  }

  override func application(
    _ application: UIApplication,
    didRegisterForRemoteNotificationsWithDeviceToken deviceToken: Data
  ) {
    notifications.registered(deviceToken)
  }

  override func application(
    _ application: UIApplication,
    didFailToRegisterForRemoteNotificationsWithError error: Error
  ) {
    notifications.registered(nil)
  }

  override func application(
    _ application: UIApplication,
    didReceiveRemoteNotification userInfo: [AnyHashable: Any],
    fetchCompletionHandler done: @escaping (UIBackgroundFetchResult) -> Void
  ) {
    notifications.arrived(userInfo) { done(.noData) }
  }
}

/// What lib/notifications.dart asks of the phone, and what it hears back.
/// docs/notifications.md describes what a notification holds.
final class Notifications: NSObject, UNUserNotificationCenterDelegate {
  private let center = UNUserNotificationCenter.current()
  private var channel: FlutterMethodChannel?
  /// Answers once Apple has named this phone, or will not.
  private var asked: [FlutterResult] = []
  /// The one the user tapped, until the app takes it.
  private var tapped: [String: Any]?
  /// The account and the channel on screen, which stay quiet.
  private var showing: [String: Any] = [:]
  /// Who is signed in on this phone, once the app has said.
  private var accounts: Set<String>?
  /// What the user asked in notifications, until the app takes it.
  private var acts: [[String: Any]] = []
  /// Told once the app has done it, which lets the phone put it to sleep.
  private var finished: [() -> Void] = []
  /// Whether the app still wants notifications when the user has answered.
  private var wanted = false

  func connect(_ messenger: FlutterBinaryMessenger) {
    let channel = FlutterMethodChannel(name: "matty/notifications", binaryMessenger: messenger)
    channel.setMethodCallHandler { [weak self] call, answer in
      self?.handle(call, answer)
    }
    self.channel = channel
    center.setNotificationCategories([
      UNNotificationCategory(
        identifier: "message",
        actions: [
          UNTextInputNotificationAction(
            identifier: "reply", title: "Reply", options: [],
            textInputButtonTitle: "Send", textInputPlaceholder: "Reply"),
          UNNotificationAction(identifier: "read", title: "Mark as read", options: []),
        ],
        intentIdentifiers: [])
    ])
  }

  private func handle(_ call: FlutterMethodCall, _ answer: @escaping FlutterResult) {
    let arguments = call.arguments as? [String: Any] ?? [:]
    switch call.method {
    case "register":
      wanted = true
      // The system asks the user the first time only.
      center.requestAuthorization(options: [.alert, .badge, .sound]) { allowed, _ in
        DispatchQueue.main.async {
          guard allowed, self.wanted else { return answer(nil) }
          self.asked.append(answer)
          UIApplication.shared.registerForRemoteNotifications()
        }
      }
    case "ask":
      center.requestAuthorization(options: [.alert, .badge, .sound]) { _, _ in
        DispatchQueue.main.async { answer(nil) }
      }
    case "notify":
      // Asked here too, for someone who has not been.
      center.requestAuthorization(options: [.alert, .badge, .sound]) { allowed, _ in
        guard allowed else { return }
        let content = UNMutableNotificationContent()
        content.title = arguments["title"] as? String ?? ""
        content.subtitle = arguments["server"] as? String ?? ""
        content.body = arguments["body"] as? String ?? ""
        content.sound = .default
        var about = arguments
        for word in ["title", "body", "server", "author", "words"] { about[word] = nil }
        if arguments["reply"] as? String ?? "" != "" { content.categoryIdentifier = "message" }
        content.userInfo = ["matty": about]
        let root = arguments["root"] as? String ?? ""
        content.threadIdentifier = root.isEmpty ? arguments["channel"] as? String ?? "" : root
        self.center.add(
          UNNotificationRequest(
            identifier: UUID().uuidString, content: content, trigger: nil))
      }
      answer(nil)
    case "refused":
      center.getNotificationSettings { settings in
        DispatchQueue.main.async { answer(settings.authorizationStatus == .denied) }
      }
    case "app":
      answer(["platform": "apple", "app": Bundle.main.bundleIdentifier ?? ""])
    case "settings":
      var settings = UIApplication.openSettingsURLString
      if #available(iOS 16, *) { settings = UIApplication.openNotificationSettingsURLString }
      if let settings = URL(string: settings) { UIApplication.shared.open(settings) }
      answer(nil)
    case "key":
      // Null when there is no place for one, and then nothing can be sealed.
      let key = try? PushKeys.key(for: arguments["account"] as? String ?? "")
      answer(key)
    case "unregister":
      wanted = false
      UIApplication.shared.unregisterForRemoteNotifications()
      answer(nil)
    case "accounts":
      let here = Set(arguments["keys"] as? [String] ?? [])
      accounts = here
      try? PushKeys.keep(here)
      remove({ !self.isHere($0) }) { answer(nil) }
    case "tapped":
      answer(tapped)
      tapped = nil
    case "showing":
      showing = arguments
      remove({ Self.agree(arguments, $0) }) { answer(nil) }
    case "over":
      remove({ Self.agree(arguments, $0) }) { answer(nil) }
    case "asked":
      answer(acts)
      acts = []
    case "done":
      finish()
      answer(nil)
    case "badge":
      UIApplication.shared.applicationIconBadgeNumber = arguments["count"] as? Int ?? 0
      answer(nil)
    default:
      answer(FlutterMethodNotImplemented)
    }
  }

  private func finish() {
    finished.forEach { $0() }
    finished = []
  }

  func registered(_ token: Data?) {
    let answers = asked
    asked = []
    let named = token.map { token -> [String: Any] in
      [
        "platform": "apple",
        "app": Bundle.main.bundleIdentifier ?? "",
        "token": token.map { String(format: "%02x", $0) }.joined(),
        "sandbox": Self.sandbox,
      ]
    }
    answers.forEach { $0(named) }
  }

  /// Whether Apple's test service delivers to this build. Only one from the
  /// App Store or TestFlight has no profile in it.
  private static let sandbox: Bool = {
    #if targetEnvironment(simulator)
      return true
    #else
      guard
        let path = Bundle.main.path(forResource: "embedded", ofType: "mobileprovision"),
        let profile = try? String(contentsOfFile: path, encoding: .isoLatin1)
      else { return false }
      let environment = "<key>aps-environment</key>\\s*<string>development</string>"
      return profile.range(of: environment, options: .regularExpression) != nil
    #endif
  }()

  /// What came without anything to show. The Notify extension opens the rest.
  func arrived(_ userInfo: [AnyHashable: Any], done: @escaping () -> Void) {
    guard let sealed = Sealed.open(userInfo) else { return readElsewhere(userInfo, done: done) }
    let count = {
      if let badge = sealed.badge { UIApplication.shared.applicationIconBadgeNumber = badge }
      done()
    }
    switch sealed.type {
    case "clear": remove({ Self.agree(sealed.about, $0) }, done: count)
    case "badge": count()
    default: done()
    }
  }

  /// The user read a channel on another device.
  private func readElsewhere(_ userInfo: [AnyHashable: Any], done: @escaping () -> Void) {
    guard let read = userInfo["matty"] as? [String: Any], read["read"] as? Bool == true else {
      return done()
    }
    remove({ Self.agree(read, $0) }, done: done)
  }

  /// Takes the notifications off the phone that `isOver` picks.
  private func remove(
    _ isOver: @escaping ([AnyHashable: Any]) -> Bool, done: @escaping () -> Void
  ) {
    center.getDeliveredNotifications { delivered in
      DispatchQueue.main.async {
        let over = delivered.filter { isOver($0.request.content.userInfo) }
        self.center.removeDeliveredNotifications(withIdentifiers: over.map(\.request.identifier))
        done()
      }
    }
  }

  /// Whether a notification is from this channel, or this thread in it.
  private static func agree(_ place: [String: Any], _ userInfo: [AnyHashable: Any]) -> Bool {
    guard place["account"] is String, let from = userInfo["matty"] as? [String: Any]
    else { return false }
    return ["account", "channel", "root"].allSatisfy { key in
      from[key] as? String ?? "" == place[key] as? String ?? ""
    }
  }

  /// Whether a notification is for someone who is signed in here.
  private func isHere(_ userInfo: [AnyHashable: Any]) -> Bool {
    guard let accounts else { return true }
    let account = (userInfo["matty"] as? [String: Any])?["account"] as? String
    return account.map(accounts.contains) ?? false
  }

  func userNotificationCenter(
    _ center: UNUserNotificationCenter,
    willPresent notification: UNNotification,
    withCompletionHandler show: @escaping (UNNotificationPresentationOptions) -> Void
  ) {
    let about = notification.request.content.userInfo
    show(isHere(about) && !Self.agree(showing, about) ? [.banner, .list, .sound] : [])
  }

  func userNotificationCenter(
    _ center: UNUserNotificationCenter,
    didReceive response: UNNotificationResponse,
    withCompletionHandler done: @escaping () -> Void
  ) {
    let about = response.notification.request.content.userInfo["matty"] as? [String: Any]
    switch response.actionIdentifier {
    case "reply", "read":
      guard var act = about else { return done() }
      act["text"] = (response as? UNTextInputNotificationResponse)?.userText ?? ""
      acts.append(act)
      finished.append(done)
      channel?.invokeMethod("asked", arguments: nil)
      // The phone stops an app that takes too long.
      DispatchQueue.main.asyncAfter(deadline: .now() + 20) { self.finish() }
    default:
      tapped = about
      channel?.invokeMethod("tapped", arguments: nil)
      done()
    }
  }
}
