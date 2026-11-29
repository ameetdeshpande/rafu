import SwiftUI

extension ConductorSettingsModel {
    /// One app-wide model for the Agents pane of every window, so the
    /// Enabled switch and the default model agree across windows. Its
    /// construction reads two preference stores and starts no process.
    static let shared = ConductorSettingsModel()
}

/// The default model of one agent: a menu of the known models, Refresh List
/// (for a CLI that can list its models), and Custom… (a small sheet with one
/// field). Made from the former Settings ▸ Agents table cell; the model and
/// its stores are the same.
struct AgentDefaultModelMenu: View {
    let row: ConductorSettingsModel.Row
    let model: ConductorSettingsModel

    @State private var refreshTask: Task<Void, Never>?
    @State private var isCustomSheetPresented = false

    var body: some View {
        Menu {
            Picker("Default model", selection: model.defaultModelBinding(for: row.id)) {
                Text(ConductorModelResolution.unsetLabel).tag("")
                ForEach(model.availableModels(for: row.id)) { choice in
                    Text(choice.displayName).tag(choice.id)
                }
                if let resolved = model.resolvedModelChoice(for: row.id),
                    resolved.source == .custom
                {
                    Text("\(resolved.displayName) (custom)").tag(resolved.id)
                }
            }
            .pickerStyle(.inline)
            Divider()
            if row.supportsModelDiscovery {
                Button("Refresh List") {
                    refreshTask?.cancel()
                    refreshTask = Task { await model.refreshModels(for: row.id) }
                }
                .disabled(model.modelRefreshState(for: row.id) == .refreshing)
            }
            Button("Custom…") { isCustomSheetPresented = true }
        } label: {
            Text(currentName)
                .lineLimit(1)
                .truncationMode(.middle)
        }
        .menuStyle(.borderlessButton)
        .fixedSize(horizontal: false, vertical: true)
        .frame(minWidth: 0)
        .help("The model \(row.displayName) starts with")
        .accessibilityLabel("\(row.displayName) default model")
        .accessibilityValue(currentName)
        .onDisappear { refreshTask?.cancel() }
        .sheet(isPresented: $isCustomSheetPresented) {
            AgentCustomModelSheet(row: row, model: model)
        }
    }

    private var currentName: String {
        model.resolvedModelChoice(for: row.id)?.displayName ?? ConductorModelResolution.unsetLabel
    }
}

/// One field for a model ID that the list does not offer.
private struct AgentCustomModelSheet: View {
    let row: ConductorSettingsModel.Row
    let model: ConductorSettingsModel

    @Environment(\.dismiss) private var dismiss
    @State private var draft = ""
    @FocusState private var isFocused: Bool

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            RafuSheetHeader(
                icon: "cpu",
                title: "Custom Model for \(row.displayName)",
                subtitle:
                    "Type the model ID that \(row.displayName) accepts. Rafu does not check that it exists."
            )
            TextField("Model ID", text: $draft)
                .textFieldStyle(.roundedBorder)
                .focused($isFocused)
                .accessibilityLabel("\(row.displayName) custom model identifier")
                .onSubmit(save)
            if model.modelRefreshState(for: row.id) == .unsupported {
                Text("This CLI has no model-listing command; enter one by hand instead.")
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }
            HStack {
                Button("Cancel", role: .cancel) { dismiss() }
                    .buttonStyle(RafuSecondaryButtonStyle())
                    .keyboardShortcut(.cancelAction)
                Spacer()
                Button("Use Model", action: save)
                    .buttonStyle(RafuProminentButtonStyle())
                    .keyboardShortcut(.defaultAction)
            }
        }
        .padding(RafuMetrics.sheetPadding)
        .frame(width: 400)
        .onAppear {
            draft = model.defaultModel(for: row.id)
            isFocused = true
        }
    }

    private func save() {
        model.setDefaultModel(draft, for: row.id)
        dismiss()
    }
}
