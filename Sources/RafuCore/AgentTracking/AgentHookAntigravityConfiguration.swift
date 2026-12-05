import Foundation

/// The hook merge for Antigravity (`~/.gemini/config/hooks.json`).
///
/// Each top-level key of that file is a **hook name** whose value maps event
/// names to handler lists. `SessionStart`, `PreInvocation`,
/// `PostInvocation`, and `Stop` take a flat list of handler objects;
/// `PreToolUse` takes the grouped form (`[{"matcher":"*","hooks":[…]}]`).
///
/// Rafu writes only under its own hook name (`rafu-activity` and
/// `rafu-answers`, with a `rafu-lightning-` prefix for Rafu Lightning), so
/// the two app variants never edit each other's entries. A handler is
/// Rafu's when its command starts with this app's quoted helper path; a
/// handler that a person added under the same name is kept. Keys are written
/// sorted; array order is kept.
enum AgentHookAntigravityConfiguration {
    /// The events that use the grouped matcher form.
    static let groupedEventNames: Set<String> = ["PreToolUse", "PostToolUse"]

    /// Rafu's hook name for `scope` in the app variant `identity`.
    static func hookName(scope: AgentHookScope, identity: RafuAppIdentity) -> String {
        let prefix = identity.isLightning ? "rafu-lightning-" : "rafu-"
        switch scope {
        case .activity: return prefix + "activity"
        case .answers: return prefix + "answers"
        }
    }

    static func plan(
        destination: URL,
        existing: Data?,
        helper: URL,
        spool: URL,
        removing: Bool,
        scope: AgentHookScope,
        identity: RafuAppIdentity,
        id: UUID
    ) throws -> AgentHookChange {
        var document = try existing.map(AgentHookConfiguration.parse) ?? [:]
        // The activity Disconnect also removes the answer hook: without the
        // activity hooks Rafu does not drain the spool.
        let scopes: [AgentHookScope] =
            removing && scope == .activity ? [.activity, .answers] : [scope]
        for name in scopes.map({ hookName(scope: $0, identity: identity) }) {
            if let value = document[name], !(value is [String: Any]) {
                throw AgentHookConfigurationError.unexpectedStructure
            }
        }
        let baseCommand =
            scope == .answers
            ? AgentHookConfiguration.answerCommand(helper: helper, provider: .agy, spool: spool)
            : AgentHookConfiguration.command(helper: helper, provider: .agy, spool: spool)
        var changed: [String] = []
        var preview: [String: Any] = [:]
        for current in scopes {
            let name = hookName(scope: current, identity: identity)
            var named = document[name] as? [String: Any] ?? [:]
            var previewNamed: [String: [Any]] = [:]
            for event in AgentHookConfiguration.eventNames(provider: .agy, scope: current) {
                if let value = named[event], !(value is [Any]) {
                    throw AgentHookConfigurationError.unexpectedStructure
                }
                // `Stop` runs the message note mode; an entry of an older
                // Rafu without the flag is replaced.
                let hookCommand = command(
                    for: event, scope: current, base: baseCommand)
                let grouped = groupedEventNames.contains(event)
                var entries = named[event] as? [Any] ?? []
                let alreadyExact =
                    !removing
                    && entries.contains { commands(in: $0, grouped: grouped).contains(hookCommand) }
                var removed: [[String: Any]] = []
                entries = entries.compactMap { entry in
                    let result = without(entry, grouped: grouped) { candidate in
                        let owned = AgentHookConfiguration.isRafuCommand(candidate, helper: helper)
                        return owned && (removing || candidate != hookCommand)
                    }
                    removed += result.removed
                    return result.entry
                }
                let adds = !removing && !alreadyExact
                if adds {
                    let added = entry(command: hookCommand, grouped: grouped)
                    entries.append(added)
                    previewNamed[event] = [added]
                } else if removing, !removed.isEmpty {
                    previewNamed[event] = removed
                }
                if !removed.isEmpty || adds { changed.append(event) }
                if entries.isEmpty {
                    named.removeValue(forKey: event)
                } else {
                    named[event] = entries
                }
            }
            if !previewNamed.isEmpty { preview[name] = previewNamed }
            if named.isEmpty {
                document.removeValue(forKey: name)
            } else {
                document[name] = named
            }
        }
        let options: JSONSerialization.WritingOptions = [
            .prettyPrinted, .sortedKeys, .withoutEscapingSlashes,
        ]
        let after = try JSONSerialization.data(withJSONObject: document, options: options)
        let previewData = try JSONSerialization.data(withJSONObject: preview, options: options)
        return AgentHookChange(
            id: id,
            provider: .agy,
            scope: scope,
            destination: destination,
            removing: removing,
            command: baseCommand,
            preview: String(decoding: previewData, as: UTF8.self),
            changedEvents: changed,
            before: existing,
            after: after + Data("\n".utf8))
    }

    /// Whether Rafu's hook of `scope` has a Rafu handler of that scope for
    /// every event of the scope, or with `requireAll: false` for at least
    /// one event.
    static func hasRafuEntries(
        scope: AgentHookScope, existing: Data?, helper: URL, identity: RafuAppIdentity,
        requireAll: Bool = true
    ) -> Bool {
        let events = AgentHookConfiguration.eventNames(provider: .agy, scope: scope)
        guard !events.isEmpty, let existing,
            let document = try? AgentHookConfiguration.parse(existing),
            let named = document[hookName(scope: scope, identity: identity)] as? [String: Any]
        else { return false }
        let hasEntry = { (event: String) -> Bool in
            guard let entries = named[event] as? [Any] else { return false }
            let grouped = groupedEventNames.contains(event)
            return entries.contains { entry in
                commands(in: entry, grouped: grouped).contains {
                    belongs($0, to: scope, helper: helper)
                }
            }
        }
        return requireAll ? events.allSatisfy(hasEntry) : events.contains(where: hasEntry)
    }

    /// The command of `event`: `base` with `messageNoteFlag` for the
    /// activity `Stop`, else `base`.
    private static func command(for event: String, scope: AgentHookScope, base: String)
        -> String
    {
        scope == .activity && AgentHookConfiguration.usesMessageNote(provider: .agy, event: event)
            ? base + " " + AgentHookConfiguration.messageNoteFlag : base
    }

    /// Whether every activity event has a Rafu handler in the form this Rafu
    /// writes: `Stop` ends with `messageNoteFlag`, the other events do not.
    /// The spool path is not compared (`plan` replaces an older spool path).
    static func hasCurrentActivityEntries(
        existing: Data?, helper: URL, identity: RafuAppIdentity
    ) -> Bool {
        let events = AgentHookConfiguration.eventNames(provider: .agy, scope: .activity)
        guard let existing,
            let document = try? AgentHookConfiguration.parse(existing),
            let named = document[hookName(scope: .activity, identity: identity)]
                as? [String: Any]
        else { return false }
        let suffix = " " + AgentHookConfiguration.messageNoteFlag
        return events.allSatisfy { event in
            guard let entries = named[event] as? [Any] else { return false }
            let wantsNote = AgentHookConfiguration.usesMessageNote(provider: .agy, event: event)
            return entries.contains { entry in
                commands(in: entry, grouped: false).contains { command in
                    belongs(command, to: .activity, helper: helper)
                        && command.hasSuffix(suffix) == wantsNote
                }
            }
        }
    }

    /// Whether any handler under any hook name runs `helper`.
    static func referencesHelper(existing: Data?, helper: URL) -> Bool {
        guard let existing, let document = try? AgentHookConfiguration.parse(existing) else {
            return false
        }
        return document.values.contains { value in
            guard let named = value as? [String: Any] else { return false }
            return named.values.contains { list in
                guard let entries = list as? [Any] else { return false }
                return entries.contains { entry in
                    (commands(in: entry, grouped: false) + commands(in: entry, grouped: true))
                        .contains { AgentHookConfiguration.isRafuCommand($0, helper: helper) }
                }
            }
        }
    }

    private static func belongs(_ command: String, to scope: AgentHookScope, helper: URL) -> Bool {
        switch scope {
        case .activity:
            AgentHookConfiguration.isRafuCommand(command, helper: helper)
                && !AgentHookConfiguration.isAnswerCommand(command, helper: helper)
        case .answers: AgentHookConfiguration.isAnswerCommand(command, helper: helper)
        }
    }

    private static func handler(command: String) -> [String: Any] {
        [
            "type": "command", "command": command,
            "timeout": AgentHookConfiguration.hookTimeoutSeconds,
        ]
    }

    private static func entry(command: String, grouped: Bool) -> [String: Any] {
        grouped
            ? ["matcher": "*", "hooks": [handler(command: command)]] : handler(command: command)
    }

    /// The command strings of one handler (flat) or one matcher group.
    private static func commands(in entry: Any, grouped: Bool) -> [String] {
        guard let entry = entry as? [String: Any] else { return [] }
        if grouped {
            let children = entry["hooks"] as? [[String: Any]] ?? []
            return children.compactMap(command(of:))
        }
        return command(of: entry).map { [$0] } ?? []
    }

    private static func command(of handler: [String: Any]) -> String? {
        let type = handler["type"] as? String
        guard type == nil || type == "command" else { return nil }
        return handler["command"] as? String
    }

    /// `entry` without the handlers `dropping` selects; `nil` when nothing
    /// is left. `removed` holds what was dropped, for the review preview.
    private static func without(
        _ entry: Any, grouped: Bool, dropping: (String) -> Bool
    ) -> (entry: Any?, removed: [[String: Any]]) {
        guard let object = entry as? [String: Any] else { return (entry, []) }
        if !grouped {
            guard let command = command(of: object), dropping(command) else {
                return (entry, [])
            }
            return (nil, [object])
        }
        guard let children = object["hooks"] as? [[String: Any]] else { return (entry, []) }
        var kept: [[String: Any]] = []
        var dropped: [[String: Any]] = []
        for child in children {
            if let command = command(of: child), dropping(command) {
                dropped.append(child)
            } else {
                kept.append(child)
            }
        }
        if dropped.isEmpty { return (entry, []) }
        var removed = object
        removed["hooks"] = dropped
        if kept.isEmpty { return (nil, [removed]) }
        var copy = object
        copy["hooks"] = kept
        return (copy, [removed])
    }
}
