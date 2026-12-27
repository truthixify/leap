import Foundation
import Combine

enum Sample: String, CaseIterable {
    case rewrite = "Rewrite"
    case mistake = "Wrong type"
    case corrected = "Corrected"
    case unfinished = "Unfinished"
    case unsupported = "Unsupported tactic"
    case missing = "Missing import"
    case assumption = "With an axiom"

    var source: String {
        switch self {
        case .rewrite:
            return "theorem swap (x y : Nat) :\n    x + y = y + x := by\n  rw [Nat.add_comm]"
        case .mistake:
            return "theorem copy (P : Prop) (p : P) : P := by\n  exact P"
        case .corrected:
            return "theorem copy (P : Prop) (p : P) : P := by\n  exact p"
        case .unfinished:
            return "theorem unfinished (P : Prop) : P := by\n  sorry"
        case .unsupported:
            return "theorem trial (P : Prop) (p : P) : P := by\n  exact?"
        case .missing:
            return "import Mathlib\n\ntheorem carry (P : Prop) (p : P) : P := p"
        case .assumption:
            return "axiom premise : False\ntheorem conditional : False := premise"
        }
    }
}

struct Reply: Decodable, Sendable {
    struct Diagnostic: Decodable {
        let phase: String
        let warning: Bool
        let text: String
        let start: Int?
        let end: Int?

        func location(in source: String) -> String? {
            guard let start, let end, start >= 0, start <= end, end <= source.utf8.count else { return nil }
            let prefix = source.utf8.prefix(start)
            let line = 1 + prefix.filter { $0 == 10 }.count
            let column = 1 + String(decoding: prefix.reversed().prefix { $0 != 10 }.reversed(), as: UTF8.self).count
            return "Line \(line), column \(column) · bytes \(start)..<\(end)"
        }
    }

    struct Evidence: Decodable {
        let targets: [String]
        let assumptions: [String]
        let dependencies: Int
        let bytes: Int
    }

    struct Timing: Codable {
        let open: Int?
        let check: Int
        let load: Int
        let elaborate: Int
        let dependenciesAndKernel: Int
        let export: Int
    }

    let revision: UInt64
    let status: String
    let message: String?
    let diagnostics: [Diagnostic]
    let evidence: Evidence?
    let timing: Timing?
    let imports: [String]?

    var checked: Bool { status == "Checked" && evidence != nil }

    var title: String {
        switch status {
        case "Checked": return checked ? "Kernel checked" : "Missing evidence"
        case "SyntaxError": return "Syntax error"
        case "TypeError": return "Type error"
        case "MissingImport": return "Import unavailable"
        case "Incompatible": return "Environment mismatch"
        case "Limit": return "Limit reached"
        case "Internal": return "Check failed"
        default: return status
        }
    }
}

private struct Input: Encodable, Sendable {
    let directory: String
    let digest: String
    let source: String
}

private func run(_ revision: UInt64, _ data: Data) -> Reply? {
    data.withUnsafeBytes { bytes in
        guard let pointer = leap_example_check(revision, bytes.bindMemory(to: UInt8.self).baseAddress, bytes.count)
        else { return nil }
        defer { leap_example_free(pointer) }
        let json = Data(bytes: pointer, count: strlen(pointer))
        return try? JSONDecoder().decode(Reply.self, from: json)
    }
}

@MainActor
final class Editor: ObservableObject {
    @Published var source = Sample.rewrite.source {
        didSet {
            reply = nil
            error = nil
            cancel()
        }
    }
    @Published private(set) var reply: Reply?
    @Published private(set) var error: String?
    @Published private(set) var active: UInt64?
    @Published private(set) var stopping = false

    func cancel() {
        guard let active, !stopping else { return }
        stopping = true
        leap_example_cancel(active)
    }

    func check() async {
        guard active == nil else { return }
        error = nil
        reply = nil
        guard let directory = Bundle.main.url(forResource: "LeanData", withExtension: nil) else {
            error = "Missing LeanData. Run the preparation script and rebuild."
            return
        }
        let input = Input(directory: directory.path, digest: expectedDigest, source: source)
        guard let data = try? JSONEncoder().encode(input) else {
            error = "Could not encode the source."
            return
        }
        let revision = leap_example_begin()
        guard revision != 0 else {
            error = "The checker is busy."
            return
        }
        active = revision
        let result = await Task.detached(priority: .userInitiated) { run(revision, data) }.value
        defer {
            active = nil
            stopping = false
        }
        guard source.utf8.elementsEqual(input.source.utf8) else { return }
        guard let result, result.revision == revision else {
            error = "No result for this revision."
            return
        }
        guard !stopping || result.status == "Internal" else {
            error = "Check cancelled."
            return
        }
        reply = result
    }

    #if DEBUG
    func runSamplesIfRequested() async {
        guard ProcessInfo.processInfo.arguments.contains("--test-samples") else { return }
        var results: [[String: String]] = []
        for sample in Sample.allCases + [.rewrite] {
            source = sample.source
            let cleared = reply == nil && error == nil
            await check()
            results.append([
                "sample": sample.rawValue,
                "cleared": String(cleared),
                "status": reply?.status ?? error ?? "No result",
                "targets": reply?.evidence?.targets.joined(separator: ", ") ?? "",
                "assumptions": reply?.evidence?.assumptions.joined(separator: ", ") ?? "",
                "check": String(reply?.timing?.check ?? -1),
                "open": String(reply?.timing?.open ?? -1)
            ])
        }
        do {
            try JSONEncoder().encode(results).write(to: URL.documentsDirectory.appending(path: "samples.json"), options: .atomic)
        } catch {
            self.error = error.localizedDescription
        }
    }
    #endif
}
