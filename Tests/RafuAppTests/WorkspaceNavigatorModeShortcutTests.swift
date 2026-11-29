import Testing

@testable import RafuApp

@Suite("Navigator mode shortcuts")
struct WorkspaceNavigatorModeShortcutTests {
    @Test("Digits are one to eight, in rail order, with Agents between Ensembles and History")
    func digitsAreOneToEightInRailOrder() {
        let digits = WorkspaceNavigatorMode.allCases.map(\.shortcutDigit)
        #expect(digits == ["1", "2", "3", "4", "5", "6", "7", "8"])
        #expect(
            WorkspaceNavigatorMode.allCases == [
                .files, .search, .sourceControl, .terminals, .ensemble, .agents, .history,
                .meetings,
            ])
    }

    @Test("Labels show the full shortcut")
    func labelsShowTheFullShortcut() {
        #expect(WorkspaceNavigatorMode.files.shortcutLabel == "⌘1")
        #expect(WorkspaceNavigatorMode.agents.shortcutLabel == "⌘6")
        #expect(WorkspaceNavigatorMode.history.shortcutLabel == "⌘7")
        #expect(WorkspaceNavigatorMode.terminals.shortcutHint == "Command 4")
        #expect(WorkspaceNavigatorMode.meetings.shortcutLabel == "⌘8")
        #expect(WorkspaceNavigatorMode.agents.title == "Agents")
        #expect(WorkspaceNavigatorMode.agents.symbolName == AgentSymbols.agentTerminal)
    }

    @Test("The rail tooltip names the shortcut for a usable icon only")
    func tooltipNamesTheShortcut() {
        #expect(
            NavigatorRailPresentation.tooltip(
                title: "Search", isEnabled: true, isActive: false, shortcut: "⌘2")
                == "Search (⌘2)")
        #expect(
            NavigatorRailPresentation.tooltip(
                title: "Files", isEnabled: true, isActive: true, shortcut: "⌘1")
                == "Hide Files (⌘1)")
        #expect(
            NavigatorRailPresentation.tooltip(
                title: "History", isEnabled: false, isActive: false, shortcut: "⌘7")
                == "History — open a folder first")
    }

    @MainActor
    @Test("Agents is usable with no folder open, and ⌘6 shows it")
    func agentsNeedsNoFolder() {
        let session = WorkspaceSession()
        #expect(session.descriptor == nil)
        #expect(session.isNavigatorModeAvailable(.agents))
        #expect(session.navigatorModeUnavailableReason(.agents) == nil)
        session.switchNavigator(to: .agents)
        #expect(session.navigatorMode == .agents)
        #expect(!session.isSidebarCollapsed)
    }
}
