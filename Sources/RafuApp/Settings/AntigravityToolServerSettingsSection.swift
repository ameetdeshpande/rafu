import Foundation
import Observation
import RafuCore
import SwiftUI

/// Settings ▸ Ensemble ▸ Antigravity Tools. Connect and Disconnect are two
/// steps: `prepare` reads `~/.gemini/config/mcp_config.json` and builds a
/// reviewed change; only `apply`, after the person confirms the sheet,
/// writes. All file work runs off the main actor.
@MainActor
@Observable
final class AntigravityToolServerSetupModel {
    enum Status: Equatable {
        case unknown
        case notConnected
        case connected
        /// Rafu's entry names another `rafu` program (the app moved).
        case stale
    }

    private(set) var status: Status = .unknown
    /// The change waiting for review; drives the sheet.
    var pendingChange: AntigravityToolServerConfiguration.Change?
    private(set) var isBusy = false
    private(set) var message: String?

    @ObservationIgnored let destination: URL
    @ObservationIgnored let entryName: String
    @ObservationIgnored private let cliPath: String

    init(
        home: URL = FileManager.default.homeDirectoryForCurrentUser,
        cliURL: URL = CLIInstaller().source,
        identity: RafuAppIdentity = .current
    ) {
        destination = AntigravityToolServerConfiguration.destination(home: home)
        entryName = AntigravityToolServerConfiguration.entryName(for: identity)
        cliPath = cliURL.path
    }

    /// Reads the file off the main actor.
    func refresh() async {
        let result = await AntigravityToolServerSetupIO.status(
            destination: destination, cliPath: cliPath, entryName: entryName)
        status = Self.status(result)
    }

    /// Builds the reviewed change. Writes nothing.
    func prepare(removing: Bool) {
        guard !isBusy else { return }
        isBusy = true
        message = nil
        let destination = destination
        let cliPath = cliPath
        let entryName = entryName
        Task {
            defer { isBusy = false }
            let result = await AntigravityToolServerSetupIO.prepare(
                destination: destination, cliPath: cliPath, entryName: entryName,
                removing: removing)
            switch result {
            case .success(let change): pendingChange = change
            case .failure(let error): message = Self.explanation(error)
            }
        }
    }

    /// Writes the reviewed change.
    func apply() {
        guard let change = pendingChange, !isBusy else { return }
        isBusy = true
        Task {
            defer { isBusy = false }
            let result = await AntigravityToolServerSetupIO.apply(change)
            pendingChange = nil
            switch result {
            case .success: record(change)
            case .failure(let error): message = Self.explanation(error)
            }
        }
    }

    func cancelReview() {
        pendingChange = nil
    }

    /// Updates the row after a written change. Internal for tests.
    func record(_ change: AntigravityToolServerConfiguration.Change) {
        status = change.removing ? .notConnected : .connected
        message =
            change.removing
            ? "Rafu's tools are removed from Antigravity."
            : "Connected. Start Antigravity again in an Ensemble terminal to use Rafu's tools."
    }

    static func status(_ status: AntigravityToolServerConfiguration.Status) -> Status {
        switch status {
        case .notConnected: .notConnected
        case .connected: .connected
        case .stale: .stale
        }
    }

    /// Words for a failure. Never includes file content.
    static func explanation(_ error: AgentHookConfigurationError) -> String {
        switch error {
        case .symlinkedConfiguration:
            "The Antigravity tool file is a symbolic link. Rafu does not edit linked files; nothing was changed."
        case .unparseableConfiguration:
            "The Antigravity tool file is not valid JSON. Fix it first; nothing was changed."
        case .unexpectedStructure:
            "The Antigravity tool file has a shape Rafu does not recognise, or another entry uses Rafu's name; nothing was changed."
        case .configurationTooLarge:
            "The Antigravity tool file is larger than 1 MB; nothing was changed."
        case .changedSinceReview:
            "The file changed after the review. Review the change again; nothing was written."
        case .helperMissing, .fileSystemFailure:
            "Rafu could not read or write the Antigravity tool file. Check its permissions and try again."
        }
    }
}

/// The setup model's blocking work, always off the main actor.
nonisolated enum AntigravityToolServerSetupIO {
    @concurrent
    static func status(destination: URL, cliPath: String, entryName: String) async
        -> AntigravityToolServerConfiguration.Status
    {
        AntigravityToolServerConfiguration.readStatus(
            destination: destination, cliPath: cliPath, entryName: entryName)
    }

    @concurrent
    static func prepare(destination: URL, cliPath: String, entryName: String, removing: Bool)
        async -> Result<AntigravityToolServerConfiguration.Change, AgentHookConfigurationError>
    {
        do {
            return .success(
                try AntigravityToolServerConfiguration.prepare(
                    destination: destination, cliPath: cliPath, entryName: entryName,
                    removing: removing))
        } catch {
            return .failure(error)
        }
    }

    @concurrent
    static func apply(_ change: AntigravityToolServerConfiguration.Change) async
        -> Result<Void, AgentHookConfigurationError>
    {
        do {
            try AntigravityToolServerConfiguration.apply(change)
            return .success(())
        } catch {
            return .failure(error)
        }
    }
}

/// The section after "Antigravity Prompt": one row with the entry's state as
/// a glyph plus a word, and one button that opens the review.
struct AntigravityToolServerSettingsSection: View {
    @State private var model = AntigravityToolServerSetupModel()

    var body: some View {
        Section {
            LabeledContent {
                HStack(spacing: RafuMetrics.space3) {
                    Label(Self.word(model.status), systemImage: Self.symbol(model.status))
                        .foregroundStyle(.secondary)
                        .lineLimit(1)
                    switch model.status {
                    case .connected:
                        Button("Disconnect…") { model.prepare(removing: true) }
                            .help("Review and remove Rafu's tool entry from Antigravity")
                    case .stale:
                        Button("Update…") { model.prepare(removing: false) }
                            .help("Review and point Rafu's tool entry at this app")
                    case .notConnected, .unknown:
                        Button("Connect…") { model.prepare(removing: false) }
                            .help("Review and add Rafu's tool entry to Antigravity")
                            .disabled(model.status == .unknown)
                    }
                }
                .disabled(model.isBusy)
            } label: {
                HStack(spacing: RafuMetrics.space2) {
                    AgentIconView(cli: .antigravity, size: 16)
                        .accessibilityHidden(true)
                    Text("Rafu tools for Antigravity")
                }
            }
            .accessibilityElement(children: .contain)
            .accessibilityLabel("Rafu tools for Antigravity, \(Self.word(model.status))")
            if let message = model.message {
                Text(message)
                    .font(.callout)
                    .foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
            }
        } header: {
            Text("Antigravity Tools")
        } footer: {
            Text(EnsembleAntigravityToolsCopy.footer)
        }
        .sheet(item: $model.pendingChange) { change in
            AntigravityToolServerReviewSheet(
                change: change,
                isBusy: model.isBusy,
                onCancel: { model.cancelReview() },
                onConfirm: { model.apply() })
        }
        .task { await model.refresh() }
    }

    static func word(_ status: AntigravityToolServerSetupModel.Status) -> String {
        switch status {
        case .unknown: "Checking"
        case .notConnected: "Not connected"
        case .connected: "Connected"
        case .stale: "Needs update"
        }
    }

    static func symbol(_ status: AntigravityToolServerSetupModel.Status) -> String {
        switch status {
        case .unknown: "ellipsis.circle"
        case .notConnected: "circle.dashed"
        case .connected: "checkmark.circle"
        case .stale: "exclamationmark.triangle"
        }
    }
}

/// The words of the Antigravity Tools section.
enum EnsembleAntigravityToolsCopy {
    static let footer =
        "Rafu adds one entry to ~/.gemini/config/mcp_config.json after you review it. The entry stays in the file. It gives tools only to an Antigravity that Rafu's own agy command starts in an Ensemble terminal; everywhere else it gives no tools. No token is written. Ensemble Agent control still decides each change. If you turn on Antigravity remote control in such a terminal, the remote dashboard can reach these tools."
}

/// The review: the exact file, the exact entry, and the backup.
struct AntigravityToolServerReviewSheet: View {
    let change: AntigravityToolServerConfiguration.Change
    let isBusy: Bool
    let onCancel: () -> Void
    let onConfirm: () -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            RafuSheetHeader(
                icon: "point.3.connected.trianglepath.dotted",
                title: change.removing
                    ? "Disconnect Rafu tools from Antigravity"
                    : "Connect Rafu tools to Antigravity",
                subtitle: summary)
            LabeledContent("File") {
                Text(change.destination.path)
                    .font(.callout.monospaced())
                    .textSelection(.enabled)
                    .lineLimit(2)
                    .truncationMode(.middle)
            }
            Text(change.removing ? "Rafu removes only this entry:" : "Rafu adds this entry:")
                .font(.callout.weight(.semibold))
            ScrollView {
                Text(change.isNoOp ? "No entry to change." : change.preview)
                    .font(.caption.monospaced())
                    .textSelection(.enabled)
                    .frame(maxWidth: .infinity, alignment: .leading)
            }
            .frame(minHeight: 100, maxHeight: 200)
            Text(detail)
                .font(.caption)
                .foregroundStyle(.secondary)
                .fixedSize(horizontal: false, vertical: true)
            HStack {
                Button("Cancel", role: .cancel) { onCancel() }
                    .buttonStyle(RafuSecondaryButtonStyle())
                    .keyboardShortcut(.cancelAction)
                Spacer()
                Button(change.removing ? "Disconnect" : "Connect") { onConfirm() }
                    .buttonStyle(RafuProminentButtonStyle())
                    .keyboardShortcut(.defaultAction)
                    .disabled(isBusy)
            }
        }
        .padding(RafuMetrics.sheetPadding)
        .frame(minWidth: 520)
    }

    private var summary: String {
        if change.isNoOp {
            return change.removing
                ? "Rafu's entry is not in this file." : "Rafu's entry is already in this file."
        }
        return "One entry named \(change.entryName) changes. Other tool servers stay as they are."
    }

    private var detail: String {
        var parts: [String] = []
        if change.before != nil, !change.isNoOp {
            parts.append(
                "Rafu first saves a copy of the file next to it, named \(change.destination.lastPathComponent).rafu-backup-<date>."
            )
        }
        if !change.removing {
            parts.append(
                "Antigravity starts this program each time it starts. Outside an Ensemble terminal, the program gives no tools and ends with Antigravity. The entry holds no token."
            )
        }
        return parts.joined(separator: " ")
    }
}
