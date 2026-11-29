/// Recorded from the installed Antigravity CLI (`agy` 1.5.20) on 2026-11-29.
enum AntigravityTranscriptFixtures {
    // `agy --version </dev/null`.
    static let version = "1.5.20\n"

    // The lines of `agy --help` that the adapter checks, verbatim.
    static let help = """
        Usage of agy:
          --conversation                  Resume a previous conversation by ID
          -i                              Short alias for --prompt-interactive
          --model                         Model for the current CLI session
          --prompt-interactive            Run an initial prompt interactively and continue the session
        """

    // `agy models </dev/null 2>&1`: the status line comes from standard
    // error, each model row is `<slug><TAB><label>` on standard output.
    static let models: String = [
        "Fetching available models...",
        "gemini-4-neon-high\tGemini 4 Neon (High)",
        "gemini-4-neon-xhigh\tGemini 4 Neon (XHigh)",
        "gemini-4-neon-medium\tGemini 4 Neon (Medium)",
        "gemini-4-neon-low\tGemini 4 Neon (Low)",
        "gemini-4-carbon-medium\tGemini 4 Carbon (Medium)",
        "gemini-4-carbon-high\tGemini 4 Carbon (High)",
        "gemini-4-carbon-low\tGemini 4 Carbon (Low)",
        "gemini-4-argon-medium\tGemini 4 Argon (Medium)",
        "gemini-4-argon-high\tGemini 4 Argon (High)",
        "gemini-4-argon-low\tGemini 4 Argon (Low)",
        "gemini-4-hydrogen-high\tGemini 4 Hydrogen (High)",
        "gemini-4-hydrogen-xhigh\tGemini 4 Hydrogen (XHigh)",
        "gemini-4-hydrogen-medium\tGemini 4 Hydrogen (Medium)",
        "gemini-4-hydrogen-low\tGemini 4 Hydrogen (Low)",
        "gemini-pro-orchestrator-neon\tOrchestrator (Neon)",
        "gemini-pro-orchestrator\tOrchestrator (Carbon)",
        "gemini-pro-orchestrator-argon\tOrchestrator (Argon)",
        "gemini-3.8-flash-high\tGemini 3.8 Flash (High)",
        "gemini-3.8-flash-medium\tGemini 3.8 Flash (Medium)",
        "gemini-3.8-flash-low\tGemini 3.8 Flash (Low)",
        "claude-opus-5-5-low\tClaude Opus 5.5 (Low)",
        "claude-opus-5-5-medium\tClaude Opus 5.5 (Medium)",
        "claude-opus-5-5-high\tClaude Opus 5.5 (High)",
        "claude-sonnet-5-5-low\tClaude Sonnet 5.5 (Low)",
        "claude-sonnet-5-5-medium\tClaude Sonnet 5.5 (Medium)",
        "claude-sonnet-5-5-high\tClaude Sonnet 5.5 (High)",
        "gpt-oss-120b-medium\tGPT-OSS 120B (Medium)",
    ].map { $0 + "\n" }.joined()
}
