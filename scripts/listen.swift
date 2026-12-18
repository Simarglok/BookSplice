// BookSpliceListen: on-device speech recognition of short clips, used by the
// desktop app to show what is said at the start of each chapter.
// Usage: BookSpliceListen <language> <file>...  prints "<index>\t<text>" per file.
// Exit 2: language not available on this Mac. Exit 3: macOS older than 26.
import AVFoundation
import Foundation
import Speech

@main struct Listen {
  static func main() async {
    let args = Array(CommandLine.arguments.dropFirst())
    guard args.count >= 2 else { exit(64) }
    guard #available(macOS 26, *) else { exit(3) }
    do { try await run(args[0], Array(args.dropFirst())) } catch {
      FileHandle.standardError.write(Data("\(error.localizedDescription)\n".utf8))
      exit(1)
    }
  }
  @available(macOS 26, *)
  static func run(_ language: String, _ files: [String]) async throws {
    let supported = await DictationTranscriber.supportedLocales
    let code = Locale(identifier: language).language.languageCode
    guard let locale = supported.first(where: { $0.language.languageCode == code }) else { exit(2) }
    var installed = false
    for (i, path) in files.enumerated() {
      let t = DictationTranscriber(
        locale: locale, contentHints: [], transcriptionOptions: [.punctuation],
        reportingOptions: [], attributeOptions: [])
      if !installed, let req = try await AssetInventory.assetInstallationRequest(supporting: [t]) {
        try await req.downloadAndInstall()
      }
      installed = true
      let analyzer = SpeechAnalyzer(modules: [t])
      let text: String
      do {
        let file = try AVAudioFile(forReading: URL(fileURLWithPath: path))
        async let heard = t.results.reduce("") { $0 + String($1.text.characters) }
        if let last = try await analyzer.analyzeSequence(from: file) {
          try await analyzer.finalizeAndFinish(through: last)
        } else {
          await analyzer.cancelAndFinishNow()
        }
        text = try await heard
      } catch {
        continue
      }
      let line = text.split(whereSeparator: \.isWhitespace).joined(separator: " ")
      print("\(i)\t\(line)")
      fflush(stdout)
    }
  }
}
