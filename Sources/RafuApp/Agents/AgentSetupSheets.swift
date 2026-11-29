import RafuCore
import SwiftUI

/// The one review of an agent's Connect, Update or Disconnect: each file and
/// its exact entries (hooks, the Antigravity tool entry), and each skill file
/// Rafu writes or replaces. Nothing is written before Connect. The texts of
/// the hook and tool parts are the same as the separate review sheets.
struct AgentSetupReviewSheet: View {
    let change: AgentSetupChange
    let isBusy: Bool
    let onCancel: () -> Void
    let onConfirm: () -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            RafuSheetHeader(
                icon: "point.3.connected.trianglepath.dotted",
                title: AgentSetupReviewText.title(change),
                subtitle: AgentSetupReviewText.subtitle(change))
            ScrollView {
                VStack(alignment: .leading, spacing: 16) {
                    if let hooks = change.hooks {
                        AgentSetupReviewPart(
                            title: "Activity",
                            file: hooks.destination.path,
                            lead: hooks.removing
                                ? "Rafu removes only these entries:" : "Rafu adds these entries:",
                            preview: hooks.preview,
                            summary: AgentHookReviewSheet.summary(hooks),
                            detail: AgentHookReviewSheet.detail(hooks))
                    }
                    if let tools = change.tools {
                        AgentSetupReviewPart(
                            title: "Rafu tools",
                            file: tools.destination.path,
                            lead: tools.removing
                                ? "Rafu removes only this entry:" : "Rafu adds this entry:",
                            preview: tools.preview,
                            summary: AntigravityToolServerReviewSheet.summary(tools),
                            detail: AntigravityToolServerReviewSheet.detail(tools))
                    }
                    if !change.skills.isEmpty {
                        AgentSetupSkillsPart(skills: change.skills, removing: change.removing)
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
            }
            .frame(minHeight: 160, maxHeight: 420)
            HStack {
                Button("Cancel", role: .cancel) { onCancel() }
                    .buttonStyle(RafuSecondaryButtonStyle())
                    .keyboardShortcut(.cancelAction)
                Spacer()
                Button(AgentSetupReviewText.confirmTitle(change)) { onConfirm() }
                    .buttonStyle(RafuProminentButtonStyle())
                    .keyboardShortcut(.defaultAction)
                    .disabled(isBusy)
            }
        }
        .padding(RafuMetrics.sheetPadding)
        .frame(minWidth: 540)
    }
}

/// Pure words of the combined review.
nonisolated enum AgentSetupReviewText {
    static func title(_ change: AgentSetupChange) -> String {
        (change.removing ? "Disconnect " : "Connect ") + change.displayName
    }

    static func confirmTitle(_ change: AgentSetupChange) -> String {
        change.removing ? "Disconnect" : "Connect"
    }

    /// "Rafu changes 2 files and writes 4 skills. Other entries stay as they are."
    static func subtitle(_ change: AgentSetupChange) -> String {
        let files = (change.hooks == nil ? 0 : 1) + (change.tools == nil ? 0 : 1)
        var parts: [String] = []
        if files > 0 {
            parts.append(files == 1 ? "Rafu changes 1 file." : "Rafu changes \(files) files.")
        }
        if !change.removing, !change.skills.isEmpty {
            let count = change.skills.count
            parts.append(
                count == 1 ? "Rafu writes 1 skill." : "Rafu writes \(count) skills.")
        }
        parts.append(
            "Other entries stay as they are. Review each part, then select \(confirmTitle(change))."
        )
        return parts.joined(separator: " ")
    }

    /// The lines of one skill: "Creates SKILL.md", "Replaces references/x.md".
    static func skillLines(_ plan: ConductorSkillInstallPlan) -> [String] {
        plan.missing.map { "Creates \($0)" } + plan.different.map { "Replaces \($0)" }
    }

    static let replaceNote =
        "A file that Rafu replaces differs from this Rafu version: an older Rafu wrote it, or someone changed it. Rafu writes only the skill files listed here."

    static let disconnectSkillsNote =
        "Disconnect does not delete skill files. These folders stay; delete them in Finder if you do not want them."
}

private struct AgentSetupReviewPart: View {
    let title: String
    let file: String
    let lead: String
    let preview: String
    let summary: String
    let detail: String

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            Text(title).font(.headline)
            Text(summary)
                .font(.callout)
                .foregroundStyle(.secondary)
                .fixedSize(horizontal: false, vertical: true)
            LabeledContent("File") {
                Text(file)
                    .font(.callout.monospaced())
                    .textSelection(.enabled)
                    .lineLimit(2)
                    .truncationMode(.middle)
            }
            Text(lead).font(.callout.weight(.semibold))
            Text(preview)
                .font(.caption.monospaced())
                .textSelection(.enabled)
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(RafuMetrics.space2)
                .background(Color.secondary.opacity(0.08), in: .rect(cornerRadius: 6))
            if !detail.isEmpty {
                Text(detail)
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
            }
        }
    }
}

private struct AgentSetupSkillsPart: View {
    let skills: [ConductorSkillInstallPlan]
    let removing: Bool

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            Text("Skills").font(.headline)
            ForEach(skills, id: \.skill) { plan in
                VStack(alignment: .leading, spacing: 2) {
                    Text(plan.folder)
                        .font(.callout.monospaced())
                        .textSelection(.enabled)
                        .lineLimit(2)
                        .truncationMode(.middle)
                    if !removing {
                        ForEach(AgentSetupReviewText.skillLines(plan), id: \.self) { line in
                            Text(line)
                                .font(.caption.monospaced())
                                .foregroundStyle(.secondary)
                        }
                    }
                }
            }
            Text(
                removing
                    ? AgentSetupReviewText.disconnectSkillsNote
                    : AgentSetupReviewText.replaceNote
            )
            .font(.caption)
            .foregroundStyle(.secondary)
            .fixedSize(horizontal: false, vertical: true)
        }
    }
}
