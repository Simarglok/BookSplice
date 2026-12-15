import AVFoundation
import Foundation

let args = CommandLine.arguments
let rate = Int32(args[2])!
let total = Int64(args[3])!
let channels = Int(args[4])!
func time(_ n: Int64) -> CMTime { CMTime(value: n, timescale: rate) }
let a = AVURLAsset(
  url: URL(fileURLWithPath: args[1]), options: [AVURLAssetPreferPreciseDurationAndTimingKey: true])
guard let tr = a.tracks(withMediaType: .audio).first, a.isPlayable, tr.isDecodable else { exit(2) }
let groups = a.chapterMetadataGroups(
  withTitleLocale: a.availableChapterLocales.first ?? Locale(identifier: "und"),
  containingItemsWithCommonKeys: nil)
let chapters = groups.map {
  ["name": $0.items.first?.stringValue ?? "", "start": String($0.timeRange.start.seconds)]
}
var count: Int64 = 0
var gaps = 0
var start: Int64 = 0
var retries: [Int64] = []
while start < total {
  let length = min(total - start, Int64(rate) * 10800)
  let reader = try AVAssetReader(asset: a)
  let track = AVAssetReaderTrackOutput(
    track: tr,
    outputSettings: [
      AVFormatIDKey: kAudioFormatLinearPCM, AVSampleRateKey: Int(rate),
      AVNumberOfChannelsKey: channels, AVLinearPCMBitDepthKey: 32, AVLinearPCMIsFloatKey: true,
      AVLinearPCMIsNonInterleaved: false,
    ])
  track.alwaysCopiesSampleData = false
  reader.add(track)
  reader.timeRange = CMTimeRange(start: time(start), duration: time(length))
  guard reader.startReading() else { exit(6) }
  while let b = track.copyNextSampleBuffer() {
    let pos = CMTimeConvertScale(
      CMSampleBufferGetPresentationTimeStamp(b), timescale: rate, method: .default
    ).value
    if pos != count { gaps += 1 }
    count += Int64(CMSampleBufferGetNumSamples(b))
  }
  guard reader.status == .completed else {
    print(String(describing: reader.error))
    exit(7)
  }
  guard count > start && count <= start + length else { exit(8) }
  if count < start + length { retries.append(start + length - count) }
  start = count
}
let result: [String: Any] = [
  "short_read_frames": retries, "duration": a.duration.seconds, "chapters": chapters,
  "decoded_frames": count, "gaps": gaps, "expected": total,
]
print(String(data: try JSONSerialization.data(withJSONObject: result), encoding: .utf8)!)
