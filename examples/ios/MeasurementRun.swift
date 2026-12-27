import Foundation
#if os(iOS)
import UIKit
#endif

/// A process-cold first request followed by eleven warm repetitions of Rewrite.
/// A fresh process is required to repeat the measurement.
@MainActor
enum MeasurementRun {
    static var trial: Int? {
        let args = ProcessInfo.processInfo.arguments
        guard let i = args.firstIndex(of: "--measure"), args.indices.contains(i + 1),
              let n = Int(args[i + 1]), (1...999).contains(n) else { return nil }
        return n
    }

    struct SampleRow: Encodable {
        let revision: UInt64
        let status: String
        let wallUs: UInt64
        let cpuUs: UInt64
        let timingUs: Reply.Timing
        let dependencies: Int
        let evidenceBytes: Int
        let footprintBytes: UInt64
        let peakBytes: UInt64
        let thermal: Int
    }

    struct Trial: Encodable {
        let number: Int
        let digest: String
        let source: String
        let beforeBytes: UInt64
        let rows: [SampleRow]
        let interrupted: Bool
        let failure: String?
    }

    static func measure(editor: Editor, trial: Int, interrupted: () -> Bool, progress: (String) -> Void) async {
        #if os(iOS)
        let app = UIApplication.shared
        let previous = app.isIdleTimerDisabled
        app.isIdleTimerDisabled = true
        defer { app.isIdleTimerDisabled = previous }
        for _ in 0..<100 where app.applicationState != .active {
            try? await Task.sleep(for: .milliseconds(100))
        }
        #endif
        try? await Task.sleep(for: .milliseconds(500))
        let before = leap_example_usage()
        var rows = [SampleRow]()
        var failure: String?
        for n in 1...12 {
            #if os(iOS)
            if app.applicationState != .active || interrupted() {
                failure = "Lost foreground"
                break
            }
            #endif
            progress("Measuring \(n) of 12")
            let start = leap_example_usage()
            let t = DispatchTime.now().uptimeNanoseconds
            await editor.check()
            let elapsed = (DispatchTime.now().uptimeNanoseconds - t) / 1_000
            let end = leap_example_usage()
            #if os(iOS)
            if app.applicationState != .active || interrupted() {
                failure = "Lost foreground"
                break
            }
            #endif
            guard let result = editor.reply, result.checked, result.revision == UInt64(n),
                  let timing = result.timing, (timing.open != nil) == (n == 1),
                  let evidence = result.evidence, evidence.targets == ["swap"], evidence.assumptions.isEmpty,
                  editor.source == Sample.rewrite.source,
                  start.footprint > 0, end.peak >= end.footprint, end.cpu_us >= start.cpu_us else {
                failure = editor.error ?? editor.reply?.status ?? "Invalid reading"
                break
            }
            rows.append(SampleRow(
                revision: result.revision, status: result.status, wallUs: elapsed, cpuUs: end.cpu_us - start.cpu_us,
                timingUs: timing, dependencies: evidence.dependencies, evidenceBytes: evidence.bytes,
                footprintBytes: end.footprint, peakBytes: end.peak,
                thermal: ProcessInfo.processInfo.thermalState.rawValue
            ))
        }
        let report = Trial(number: trial, digest: expectedDigest, source: Sample.rewrite.source,
                           beforeBytes: before.footprint, rows: rows, interrupted: interrupted(), failure: failure)
        do {
            let data = try JSONEncoder().encode(report)
            #if os(iOS)
            let url = URL.documentsDirectory.appending(path: "trial-\(trial).json")
            try data.write(to: url, options: .atomic)
            #else
            FileHandle.standardOutput.write(data)
            #endif
            progress(failure ?? (report.interrupted ? "Lost foreground" : "Finished trial \(trial)"))
        } catch {
            progress("Could not save the trial. \(error.localizedDescription)")
        }
    }
}
