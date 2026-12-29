import CryptoKit
import Foundation

/// The keys that servers seal notifications with on their way through the push
/// relay, one for each account. Matty makes them, and the Notify extension
/// reads them while Matty is closed.
enum PushKeys {
  /// Where both reach them. Null in a build without the app group, which is
  /// `group.` and the app's identifier. The extension's adds `.notify` to that.
  private static var place: URL? {
    let id = Bundle.main.bundleIdentifier ?? ""
    let app = id.hasSuffix(".notify") ? String(id.dropLast(7)) : id
    return FileManager.default
      .containerURL(forSecurityApplicationGroupIdentifier: "group." + app)?
      .appendingPathComponent("push-keys.json")
  }

  /// All of them. Fails when the phone does not let anyone read them, as before
  /// it is first unlocked. Taking that for none would lose them.
  static func all() throws -> [String: String] {
    guard let place else { throw CocoaError(.fileNoSuchFile) }
    do {
      let data = try Data(contentsOf: place)
      return (try? JSONDecoder().decode([String: String].self, from: data)) ?? [:]
    } catch CocoaError.fileReadNoSuchFile {
      return [:]
    }
  }

  /// The account's key, made when it has none.
  static func key(for account: String) throws -> String {
    var keys = try all()
    if let key = keys[account] { return key }
    let key = SymmetricKey(size: .bits256).withUnsafeBytes { Data($0) }.base64EncodedString()
    keys[account] = key
    try save(keys)
    return key
  }

  /// Forgets the keys of everyone else.
  static func keep(_ accounts: Set<String>) throws {
    let keys = try all()
    let kept = keys.filter { accounts.contains($0.key) }
    if kept.count < keys.count { try save(kept) }
  }

  private static func save(_ keys: [String: String]) throws {
    guard var place else { throw CocoaError(.fileNoSuchFile) }
    try JSONEncoder().encode(keys)
      .write(to: place, options: [.atomic, .completeFileProtectionUntilFirstUserAuthentication])
    // Each write makes a new file, which has to be told again.
    var values = URLResourceValues()
    values.isExcludedFromBackup = true
    try place.setResourceValues(values)
  }
}

/// What a server sent through the push relay, which cannot read it.
/// docs/notifications.md describes it.
struct Sealed: Decodable {
  var type: String?
  var account: String?
  var channel: String?
  var root: String?
  var post: String?
  /// The message an answer goes under.
  var reply: String?
  var title: String?
  var body: String?
  var sound: Bool?
  var badge: Int?

  /// What a notification holds in `matty`, as those the app makes itself.
  var about: [String: String] {
    [
      "account": account ?? "", "channel": channel ?? "", "root": root ?? "",
      "post": post ?? "", "reply": reply ?? "",
    ]
  }

  /// Null for one that did not come through the relay, or that no key here
  /// opens.
  static func open(_ userInfo: [AnyHashable: Any]) -> Sealed? {
    guard let data = userInfo["m"] as? String, let keys = try? PushKeys.all() else { return nil }
    return Self.open(data, with: keys)
  }

  /// It does not say whose it is, so each account's key is tried. It is for
  /// the account whose key opens it, so that no server speaks for another's.
  static func open(_ data: String, with keys: [String: String]) -> Sealed? {
    guard let sealed = Data(base64Encoded: data),
      let box = try? AES.GCM.SealedBox(combined: sealed)
    else { return nil }
    for (account, key) in keys {
      guard let secret = Data(base64Encoded: key),
        let words = try? AES.GCM.open(box, using: SymmetricKey(data: secret)),
        var said = try? JSONDecoder().decode(Sealed.self, from: words)
      else { continue }
      said.account = account
      return said
    }
    return nil
  }
}
