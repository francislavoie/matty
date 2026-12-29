import Flutter
import LocalAuthentication
import PDFKit
import UIKit

/// What lib/guard.dart and lib/pdf.dart ask of the iPhone.
final class Guard: NSObject, UIDocumentInteractionControllerDelegate {
  /// The mark on a plain background, over what the phone would otherwise show
  /// of the app while it is away.
  private var cover: UIView?
  /// When it comes up: as soon as something is in front of the app, or only
  /// once the app has left the screen.
  private var hides = false
  private var covers = false
  /// What it holds is left out of screenshots, recordings and shared screens.
  private var secure: UITextField?
  /// The file on screen in the iPhone's own preview.
  private var viewing: UIDocumentInteractionController?
  private var watching: [NSObjectProtocol] = []

  func connect(_ messenger: FlutterBinaryMessenger) {
    let channel = FlutterMethodChannel(name: "matty/guard", binaryMessenger: messenger)
    channel.setMethodCallHandler { [weak self] call, answer in
      self?.handle(call, answer)
    }
    watch(UIScene.willDeactivateNotification) { [weak self] in
      if self?.hides == true { self?.show() }
    }
    watch(UIScene.didEnterBackgroundNotification) { [weak self] in
      if self?.hides == true || self?.covers == true { self?.show() }
    }
    watch(UIScene.didActivateNotification) { [weak self] in
      // There may have been no window yet when the app asked.
      if let self { protect(hides) }
      // The app says when it has drawn what is under it. It never stays
      // longer, even if the app does not.
      DispatchQueue.main.asyncAfter(deadline: .now() + 1) { self?.uncover() }
    }
  }

  private func watch(_ name: Notification.Name, _ then: @escaping () -> Void) {
    watching.append(
      NotificationCenter.default.addObserver(forName: name, object: nil, queue: .main) { _ in
        then()
      })
  }

  private func handle(_ call: FlutterMethodCall, _ answer: @escaping FlutterResult) {
    let arguments = call.arguments as? [String: Any] ?? [:]
    switch call.method {
    case "screen":
      hides = arguments["hide"] as? Bool ?? false
      covers = arguments["cover"] as? Bool ?? false
      protect(hides)
      answer(nil)
    case "uncover":
      uncover()
      answer(nil)
    case "close":
      // A share sheet or a file's preview, which would stay in front.
      window?.rootViewController?.dismiss(animated: false)
      answer(nil)
    case "unlock":
      unlock(arguments["reason"] as? String ?? "", answer)
    case "biometry":
      answer(Self.biometry)
    case "trusted":
      answer(!Self.isJailbroken)
    case "view":
      answer(view(arguments["path"] as? String ?? ""))
    case "pages":
      answer(Self.pages(arguments["path"] as? String ?? ""))
    case "page":
      let path = arguments["path"] as? String ?? ""
      let index = arguments["index"] as? Int ?? 0
      let width = arguments["width"] as? Double ?? 0
      DispatchQueue.global(qos: .userInitiated).async {
        let page = Self.page(path, index, width).map { FlutterStandardTypedData(bytes: $0) }
        DispatchQueue.main.async { answer(page) }
      }
    case "hasPicture":
      answer(UIPasteboard.general.hasImages)
    case "picture":
      answer(Self.copiedPicture())
    default:
      answer(FlutterMethodNotImplemented)
    }
  }

  private var window: UIWindow? {
    let scenes = UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }
    return scenes.compactMap { $0.windows.first { $0.rootViewController is FlutterViewController } }
      .first
  }

  // MARK: Pasting

  /// Keeps the copied picture as a file, as it was where that is a kind that
  /// servers show.
  private static func copiedPicture() -> String? {
    let board = UIPasteboard.general
    let kinds = [("com.compuserve.gif", "gif"), ("public.png", "png"), ("public.jpeg", "jpg")]
    let asItWas = kinds.lazy.compactMap { type, kind in
      board.data(forPasteboardType: type).map { ($0, kind) }
    }.first
    guard let (data, kind) = asItWas ?? board.image?.pngData().map({ ($0, "png") })
    else { return nil }
    let name = "\(UUID().uuidString.lowercased()).\(kind)"
    let file = FileManager.default.temporaryDirectory.appendingPathComponent(name)
    return (try? data.write(to: file)).map { file.path }
  }

  // MARK: Unlocking

  /// What the phone knows its owner by, when it was set up.
  private static var biometry: String? {
    let context = LAContext()
    guard context.canEvaluatePolicy(.deviceOwnerAuthenticationWithBiometrics, error: nil)
    else { return nil }
    return switch context.biometryType {
    case .faceID: "face"
    case .touchID: "touch"
    default: nil
    }
  }

  /// `open`, `failed`, `canceled`, or `unsecured` when the phone has no
  /// passcode.
  private func unlock(_ reason: String, _ answer: @escaping FlutterResult) {
    let context = LAContext()
    var problem: NSError?
    guard context.canEvaluatePolicy(.deviceOwnerAuthentication, error: &problem) else {
      let unsecured = problem?.code == LAError.passcodeNotSet.rawValue
      return answer(unsecured ? "unsecured" : "canceled")
    }
    context.evaluatePolicy(.deviceOwnerAuthentication, localizedReason: reason) { open, error in
      let failed = (error as? LAError)?.code == .authenticationFailed
      DispatchQueue.main.async { answer(open ? "open" : failed ? "failed" : "canceled") }
    }
  }

  // MARK: What the phone shows of the app

  private func show() {
    guard cover == nil, let window else { return }
    let cover = UIView(frame: window.bounds)
    cover.autoresizingMask = [.flexibleWidth, .flexibleHeight]
    cover.backgroundColor = UIColor(named: "LaunchBackground") ?? .systemBackground
    let mark = UIImageView(image: UIImage(named: "LaunchImage"))
    mark.center = CGPoint(x: cover.bounds.midX, y: cover.bounds.midY)
    mark.autoresizingMask = [
      .flexibleTopMargin, .flexibleBottomMargin, .flexibleLeftMargin, .flexibleRightMargin,
    ]
    cover.addSubview(mark)
    // Over a share sheet too, which is beside the app's own view.
    window.addSubview(cover)
    self.cover = cover
  }

  private func uncover() {
    guard UIApplication.shared.applicationState == .active else { return }
    cover?.removeFromSuperview()
    cover = nil
  }

  /// The iPhone only leaves passwords out of screenshots and recordings, so the
  /// app is drawn inside a password's box.
  private func protect(_ on: Bool) {
    if secure == nil {
      guard on, let window, let screen = window.layer.superlayer else { return }
      let field = UITextField()
      field.isUserInteractionEnabled = false
      field.isSecureTextEntry = true
      window.addSubview(field)
      field.layoutIfNeeded()
      guard let box = field.layer.sublayers?.last else { return field.removeFromSuperview() }
      screen.addSublayer(field.layer)
      box.addSublayer(window.layer)
      secure = field
    }
    secure?.isSecureTextEntry = on
  }

  // MARK: Jailbreaks

  /// What the usual jailbreaks leave behind, and whether the app can write
  /// where no app may.
  private static let isJailbroken: Bool = {
    #if targetEnvironment(simulator)
      return false
    #else
      let left = [
        "/Applications/Cydia.app", "/Applications/Sileo.app", "/Applications/Zebra.app",
        "/Library/MobileSubstrate/MobileSubstrate.dylib", "/bin/bash", "/usr/sbin/sshd",
        "/etc/apt", "/private/var/lib/apt", "/var/jb",
      ]
      if left.contains(where: FileManager.default.fileExists) { return true }
      let outside = "/private/matty-\(UUID().uuidString)"
      guard (try? Data().write(to: URL(fileURLWithPath: outside))) != nil else { return false }
      try? FileManager.default.removeItem(atPath: outside)
      return true
    #endif
  }()

  // MARK: Documents

  /// Shows a file in the iPhone's own preview, or offers the apps that open it.
  /// False when there are none.
  private func view(_ path: String) -> Bool {
    guard let screen = window?.rootViewController?.view else { return false }
    let file = UIDocumentInteractionController(url: URL(fileURLWithPath: path))
    file.delegate = self
    viewing = file
    let middle = CGRect(x: screen.bounds.midX, y: screen.bounds.midY, width: 1, height: 1)
    return file.presentPreview(animated: true)
      || file.presentOpenInMenu(from: middle, in: screen, animated: true)
  }

  func documentInteractionControllerViewControllerForPreview(
    _ controller: UIDocumentInteractionController
  ) -> UIViewController {
    window?.rootViewController ?? UIViewController()
  }

  /// The shape of each page, as its height for a width of 1. Nothing when it
  /// cannot be read, or needs a password.
  private static func pages(_ path: String) -> [Double]? {
    guard let document = PDFDocument(url: URL(fileURLWithPath: path)), !document.isLocked
    else { return nil }
    return (0..<document.pageCount).map { index in
      let size = document.page(at: index).map(shape) ?? .zero
      return size.width > 0 ? size.height / size.width : 1
    }
  }

  private static func shape(_ page: PDFPage) -> CGSize {
    let size = page.bounds(for: .cropBox).size
    return page.rotation % 180 == 0 ? size : CGSize(width: size.height, height: size.width)
  }

  /// A page as a picture so many pixels wide.
  private static func page(_ path: String, _ index: Int, _ width: Double) -> Data? {
    guard let page = PDFDocument(url: URL(fileURLWithPath: path))?.page(at: index) else {
      return nil
    }
    let size = shape(page)
    guard size.width > 0, width > 0 else { return nil }
    let whole = CGSize(width: width, height: (width * size.height / size.width).rounded())
    let format = UIGraphicsImageRendererFormat()
    format.scale = 1
    format.opaque = true
    return UIGraphicsImageRenderer(size: whole, format: format).pngData { canvas in
      UIColor.white.setFill()
      canvas.fill(CGRect(origin: .zero, size: whole))
      canvas.cgContext.translateBy(x: 0, y: whole.height)
      canvas.cgContext.scaleBy(x: width / size.width, y: -width / size.width)
      page.draw(with: .cropBox, to: canvas.cgContext)
    }
  }
}
