import SwiftUI

@main
struct LeapExample: App {
    var body: some Scene {
        WindowGroup { EditorView() }
    }
}

struct EditorView: View {
    @StateObject private var editor = Editor()
    @FocusState private var editing: Bool

    @State private var measuring = MeasurementRun.trial != nil
    @State private var progress = ""
    @State private var interrupted = false
    @Environment(\.scenePhase) private var phase

    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(alignment: .leading, spacing: 20) {
                    HStack {
                        Label("Lean 4.37.0", systemImage: "chevron.left.forwardslash.chevron.right")
                        Spacer()
                        Label("Offline · Init", systemImage: "iphone")
                    }
                    .foregroundStyle(.secondary)
                    .font(.subheadline)
                    VStack(alignment: .leading, spacing: 12) {
                        HStack {
                            Text("Example.lean").font(.headline.monospaced())
                            Spacer()
                            Menu("Examples", systemImage: "book.pages") {
                                ForEach(Sample.allCases, id: \.self) { sample in
                                    Button(sample.rawValue) {
                                        editing = false
                                        editor.source = sample.source
                                    }
                                }
                            }
                            .labelStyle(.titleAndIcon)
                            .disabled(editor.active != nil)
                        }
                        TextEditor(text: $editor.source)
                            .font(.callout.monospaced())
                            .textInputAutocapitalization(.never)
                            .autocorrectionDisabled()
                            .keyboardType(.asciiCapable)
                            .focused($editing)
                            .scrollContentBackground(.hidden)
                            .padding(10)
                            .frame(minHeight: 156)
                            .background(.background, in: RoundedRectangle(cornerRadius: 12))
                            .accessibilityLabel("Lean source")
                        if editor.active != nil {
                            HStack {
                                ProgressView()
                                Text(editor.stopping ? "Stopping…" : "Checking…")
                                Spacer()
                                Button("Cancel", role: .cancel) { editor.cancel() }
                                    .disabled(editor.stopping)
                            }
                            .frame(minHeight: 48)
                        } else {
                            Button {
                                editing = false
                                Task { await editor.check() }
                            } label: {
                                Label("Check source", systemImage: "play.fill").frame(maxWidth: .infinity)
                            }
                            .buttonStyle(.borderedProminent)
                            .controlSize(.large)
                        }
                    }
                    if !progress.isEmpty {
                        Text(progress).font(.callout)
                    }
                    if let reply = editor.reply {
                        ResultView(reply: reply, source: editor.source)
                    } else if let error = editor.error {
                        Text(error).foregroundStyle(.secondary)
                    } else if editor.active == nil {
                        Text("Try Rewrite, then Wrong type and Corrected. Each check starts with fresh declarations.")
                            .foregroundStyle(.secondary)
                    }
                }
                .padding(20)
                .frame(maxWidth: 720)
                .frame(maxWidth: .infinity)
            }
            .background(Color(uiColor: .systemGroupedBackground))
            .navigationTitle("Leap")
            .scrollDismissesKeyboard(.interactively)
            .toolbar {
                ToolbarItemGroup(placement: .keyboard) {
                    Spacer()
                    Button("Done") { editing = false }
                }
            }
            .disabled(measuring)
            .onChange(of: phase) {
                if measuring && phase == .background { interrupted = true }
            }
            .task {
                if let trial = MeasurementRun.trial {
                    await MeasurementRun.measure(editor: editor, trial: trial, interrupted: { interrupted }) {
                        progress = $0
                    }
                    measuring = false
                } else {
                    #if DEBUG
                    await editor.runSamplesIfRequested()
                    #endif
                }
            }
        }
    }
}

private struct ResultView: View {
    let reply: Reply
    let source: String

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            let conditional = !(reply.evidence?.assumptions.isEmpty ?? true)
            let success = reply.checked && !conditional
            Label(conditional ? "Checked with assumptions" : reply.title,
                  systemImage: success ? "checkmark.circle.fill" : "exclamationmark.triangle.fill")
                .foregroundStyle(success ? Color.green : Color.orange)
                .font(.headline)
            if let message = reply.message { Text(message) }
            ForEach(reply.diagnostics.indices, id: \.self) { i in
                let diagnostic = reply.diagnostics[i]
                VStack(alignment: .leading, spacing: 6) {
                    Text(diagnostic.warning ? "Warning · \(diagnostic.phase)" : diagnostic.phase)
                        .font(.caption.bold())
                    Text(diagnostic.text).font(.callout.monospaced())
                    if let location = diagnostic.location(in: source) {
                        Text(location).font(.caption).foregroundStyle(.secondary)
                    }
                }
            }
            if let evidence = reply.evidence {
                if conditional {
                    Text("Depends on \(evidence.assumptions.joined(separator: ", ")).")
                        .font(.callout.bold())
                }
                LabeledContent("Targets", value: evidence.targets.joined(separator: ", "))
                LabeledContent("Dependencies", value: String(evidence.dependencies))
                LabeledContent("Evidence", value: "\(evidence.bytes.formatted()) bytes")
            }
            if let timing = reply.timing {
                Divider()
                if let open = timing.open {
                    LabeledContent("Open environment", value: "\(open / 1000) ms")
                }
                LabeledContent("Check revision \(reply.revision)", value: "\(timing.check / 1000) ms")
            }
        }
        .font(.subheadline)
        .monospacedDigit()
        .textSelection(.enabled)
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(18)
        .background(.background, in: RoundedRectangle(cornerRadius: 16))
    }
}
