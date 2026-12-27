import Foundation

@main
struct MeasureMac {
    @MainActor static func main() async throws {
        guard let trial = MeasurementRun.trial else {
            throw CocoaError(.fileReadInvalidFileName)
        }
        await MeasurementRun.measure(editor: Editor(), trial: trial, interrupted: { false }) { _ in }
    }
}
