import UserNotifications

/// Puts the words into a notification that came through the push relay, before
/// the phone shows it. One it cannot open stays as it came, and the phone also
/// shows that one when this takes too long.
final class NotificationService: UNNotificationServiceExtension {
  private var asCame: UNNotificationContent?
  private var show: ((UNNotificationContent) -> Void)?

  override func didReceive(
    _ request: UNNotificationRequest,
    withContentHandler show: @escaping (UNNotificationContent) -> Void
  ) {
    asCame = request.content
    self.show = show
    guard let sealed = Sealed.open(request.content.userInfo), sealed.type == "message",
      let content = request.content.mutableCopy() as? UNMutableNotificationContent
    else { return show(request.content) }
    let about = sealed.about
    content.title = sealed.title ?? ""
    content.body = sealed.body ?? content.body
    if sealed.sound == false { content.sound = nil }
    if let badge = sealed.badge { content.badge = NSNumber(value: badge) }
    let root = sealed.root ?? ""
    content.threadIdentifier = root.isEmpty ? sealed.channel ?? "" : root
    // Reply and Mark as read, as AppDelegate.swift sets them up.
    if about["reply"] != "" { content.categoryIdentifier = "message" }
    content.userInfo["matty"] = about
    show(content)
  }

  override func serviceExtensionTimeWillExpire() {
    if let asCame { show?(asCame) }
  }
}
