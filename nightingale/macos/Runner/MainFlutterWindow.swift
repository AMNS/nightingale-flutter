import Cocoa
import FlutterMacOS

class MainFlutterWindow: NSWindow {
  override func awakeFromNib() {
    let flutterViewController = FlutterViewController()
    self.contentViewController = flutterViewController
    // As large as the screen allows, or as it was left the last time
    if let screen = NSScreen.main {
      self.setFrame(screen.visibleFrame.insetBy(dx: 4, dy: 4), display: true)
    }
    self.setFrameAutosaveName("Score")

    RegisterGeneratedPlugins(registry: flutterViewController)
    connect(flutterViewController)

    super.awakeFromNib()
  }

  /// See lib/mac_window.dart.
  private func connect(_ controller: FlutterViewController) {
    let channel = FlutterMethodChannel(
      name: "nightingale/window", binaryMessenger: controller.engine.binaryMessenger)
    channel.setMethodCallHandler { [weak self] call, result in
      switch call.method {
      case "show":
        let score = call.arguments as? [String: Any] ?? [:]
        let path = score["path"] as? String ?? ""
        self?.title = score["title"] as? String ?? "Nightingale"
        self?.representedURL = path.isEmpty ? nil : URL(fileURLWithPath: path)
        self?.isDocumentEdited = score["changed"] as? Bool ?? false
        result(nil)
      case "files":
        let delegate = NSApp.delegate as? AppDelegate
        result(delegate?.takeFiles(for: channel) ?? [])
      default:
        result(FlutterMethodNotImplemented)
      }
    }
  }
}
