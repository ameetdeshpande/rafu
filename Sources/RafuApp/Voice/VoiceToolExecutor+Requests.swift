import Foundation
import RafuCore

/// Where the voice request tools read the waiting agent requests and write an
/// answer. The live value reads the Up next terminals and
/// `AgentRequestStore.shared`; a test installs its own through
/// `VoiceRequestSource.override`. The only write is `choose`.
struct VoiceRequestSource {
    /// The oldest request of each terminal that has one, as the approval peek
    /// builds them.
    var entries: @MainActor () -> [ApprovalPeekEntry]
    var current: @MainActor (_ controllerID: UUID) -> CanvasAgentRequest?
    var decision: @MainActor (_ controllerID: UUID, _ key: UUID) -> CanvasAgentRequestDecision?
    var choose:
        @MainActor (
            _ controllerID: UUID, _ key: UUID, _ decision: CanvasAgentRequestDecision
        ) -> AgentRequestStore.ChooseResult

    @TaskLocal static var override: VoiceRequestSource?

    static var active: VoiceRequestSource { override ?? live }

    static var live: VoiceRequestSource {
        VoiceRequestSource(
            entries: {
                let store = AgentRequestStore.shared
                // The terminal list is read only while a request waits.
                guard !store.pending.isEmpty else { return [] }
                return NotchCompanionModel.shared.allAgentRows.compactMap { row in
                    guard row.windowID != nil, let request = store.current(for: row.id) else {
                        return nil
                    }
                    return ApprovalPeekEntry(
                        controllerID: row.id, title: row.title, cli: row.cli, request: request)
                }
            },
            current: { AgentRequestStore.shared.current(for: $0) },
            decision: { AgentRequestStore.shared.decision(for: $0, key: $1) },
            choose: {
                AgentRequestStore.shared.choose(controllerID: $0, key: $1, decision: $2)
            })
    }
}

/// The two answers voice may give.
enum VoiceRequestAnswer: String {
    case allow
    case deny

    /// The only store decision each answer may send. Never a session grant, a
    /// remember choice, a cancel or an answer to a question.
    var decision: CanvasAgentRequestDecision {
        switch self {
        case .allow: .accept
        case .deny: .decline
        }
    }
}

/// The runner for the Up next answer voice tools (`VoiceRequestTools.area`).
///
/// Rules this file keeps (the amendment to the decision record about
/// answering agent requests from the Up next row, ADR 0042):
/// - The only write is `AgentRequestStore.choose` with `.accept` or `.decline`.
/// - Voice answers a Claude Code or Codex request only, and only one that the
///   Up next row would let a person allow whole (no "Show all", not terminal
///   only, not a question, a plan, a notice or a file change).
/// - The user sees the whole request on a Confirm card first. The request is
///   read again after the card and must be the same.
/// - No request text (command, folder, permission line) goes into a tool
///   reply, a timeline row or a log. Only the card shows it.
extension VoiceToolExecutor {
    static func runRequestTool(
        _ name: String, arguments: [String: Any], host: any VoiceToolHost
    ) async -> VoiceToolOutcome {
        switch name {
        case VoiceRequestTools.listName: return listAgentRequests(source: .active)
        case VoiceRequestTools.answerName:
            return await answerAgentRequest(arguments, host: host, source: .active)
        default: return failure("unknown_tool", unknownToolMessage)
        }
    }

    static let lookAtTerminalMessage =
        "This request can be answered only in Rafu's Up next row or the terminal. Tell the user to look there."
    static let noRequestMessage = "No agent request waits in Rafu's Up next row."
    static let requestChangedMessage =
        "The request changed while the card was open. Nothing was answered. Tell the user."
    static let alreadyAnsweredMessage = "That request was already answered."

    // MARK: List

    /// The agents voice answers: a fixed list of two, never by default.
    private static let answerableAgents: Set<ConductorCLIID> = [.claudeCode, .codex]

    /// True when voice may offer `answer` for this entry now.
    static func canAnswer(
        _ entry: ApprovalPeekEntry, _ answer: VoiceRequestAnswer, source: VoiceRequestSource
    ) -> Bool {
        guard answerableAgents.contains(entry.cli),
            source.decision(entry.controllerID, entry.key) == nil,
            VoiceRequestCard.lines(for: entry.request) != nil,
            case .answer(let actions) = ApprovalPeekContent.resolve(
                request: entry.request, decision: nil, oversize: false)
        else { return false }
        switch answer {
        case .allow: return actions.primary?.decision == .accept
        case .deny: return actions.deny?.decision == .decline
        }
    }

    static func listAgentRequests(source: VoiceRequestSource) -> VoiceToolOutcome {
        let entries = source.entries()
        let items: [VoiceJSON] = entries.prefix(VoiceRequestTools.maxListed).map { entry in
            .object([
                "agent": .string(entry.cli.displayName),
                "terminal": .string(VoiceRequestCard.displayTitle(entry.title)),
                "kind": .string(entry.request.kind.rawValue),
                "voice_can_answer": .bool(
                    canAnswer(entry, .allow, source: source)
                        && canAnswer(entry, .deny, source: source)),
            ])
        }
        let output = VoiceJSON.object(["requests": .array(items)]).jsonString()
        return VoiceToolOutcome(output: output, summary: "\(items.count) waiting")
    }

    // MARK: Answer

    static func answerAgentRequest(
        _ arguments: [String: Any], host: any VoiceToolHost, source: VoiceRequestSource
    ) async -> VoiceToolOutcome {
        let spoken = (arguments["answer"] as? String)?
            .trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        guard let answer = spoken.flatMap(VoiceRequestAnswer.init(rawValue:)) else {
            return failure(
                "invalid_arguments",
                "The answer must be allow or deny. Voice cannot allow for a session or always.")
        }
        let entries = source.entries()
        guard !entries.isEmpty else { return failure("no_request", noRequestMessage) }
        guard let entry = select(entries, terminal: arguments["terminal"] as? String) else {
            let titles = entries.prefix(VoiceRequestTools.maxListed)
                .map { "\"\(VoiceRequestCard.displayTitle($0.title))\"" }.joined(separator: ", ")
            return failure(
                "which_terminal",
                "Ask the user which terminal. Waiting terminals: \(titles). Do not pick one yourself."
            )
        }
        guard canAnswer(entry, answer, source: source),
            let lines = VoiceRequestCard.lines(for: entry.request)
        else { return failure("look_at_terminal", lookAtTerminalMessage) }
        if let refusal = admitAppAction(host: host) { return refusal }

        let agent = entry.cli.displayName
        let card = VoiceConfirmRequest(
            appTool: VoiceRequestTools.answerName,
            title: "\(answer == .allow ? "Allow" : "Deny") this \(agent) request?",
            summary: ["Terminal: \(VoiceRequestCard.displayTitle(entry.title))"] + lines,
            isDestructive: false, offersSessionGrant: false,
            actionTitle: answer == .allow ? "Allow" : "Deny", requiresFullCard: true)
        let confirmation = await host.confirm(card)
        // Only a plain "Allow Once" runs the answer. A session grant is never
        // offered; if one arrives it counts as a cancel.
        guard confirmation == .allowOnce else {
            if let refusal = confirmRefusal(for: confirmation) {
                return failure(refusal.code, refusal.message)
            }
            return failure("cancelled", cancelledMessage)
        }

        // The user read this request. Answer only if it is still the same one.
        guard let again = source.current(entry.controllerID), again.key == entry.key,
            again == entry.request
        else { return failure("request_changed", requestChangedMessage) }
        switch source.choose(entry.controllerID, entry.key, answer.decision) {
        case .chosen:
            return VoiceToolOutcome(
                output: VoiceJSON.object(
                    ["status": "ok", "answered": .string(answer.rawValue)]
                ).jsonString(),
                summary: answer == .allow ? "allowed" : "denied")
        case .stale: return failure("request_changed", requestChangedMessage)
        case .alreadyChosen: return failure("already_answered", alreadyAnsweredMessage)
        case .invalid: return failure("look_at_terminal", lookAtTerminalMessage)
        }
    }

    /// The one entry the user means: an exact title (any case), else a title
    /// that holds the words. With no title, only a lone entry. Never by
    /// position; `nil` means "ask which one".
    static func select(_ entries: [ApprovalPeekEntry], terminal: String?) -> ApprovalPeekEntry? {
        let wanted = terminal?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
        guard !wanted.isEmpty else { return entries.count == 1 ? entries[0] : nil }
        let exact = entries.filter {
            $0.title.compare(wanted, options: .caseInsensitive) == .orderedSame
        }
        let matches =
            exact.isEmpty
            ? entries.filter { $0.title.range(of: wanted, options: .caseInsensitive) != nil }
            : exact
        return matches.count == 1 ? matches[0] : nil
    }
}
