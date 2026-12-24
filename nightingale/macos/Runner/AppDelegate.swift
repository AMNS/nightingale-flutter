import Cocoa
import FlutterMacOS

@main
class AppDelegate: FlutterAppDelegate {
  /// Files that were double-clicked, until the application asks for them
  private var files: [String] = []

  /// Set once it has asked
  private var channel: FlutterMethodChannel?

  override func applicationShouldTerminateAfterLastWindowClosed(_ sender: NSApplication) -> Bool {
    return true
  }

  override func applicationSupportsSecureRestorableState(_ app: NSApplication) -> Bool {
    return true
  }

  override func application(_ application: NSApplication, open urls: [URL]) {
    let paths = urls.filter { $0.isFileURL }.map { $0.path }
    if let channel = channel {
      channel.invokeMethod("opened", arguments: paths)
    } else {
      files += paths
    }
  }

  func takeFiles(for channel: FlutterMethodChannel) -> [String] {
    self.channel = channel
    defer { files = [] }
    return files
  }
}
