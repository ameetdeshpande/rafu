# Check Grok Build sign-in on request

Accepted for Windows on 30 December 2026.

Grok Build replaces Cursor in the Windows launcher. Existing Cursor settings must remain inert. The user chooses a replacement for each saved role. Detecting a program cannot establish account readiness, and Grok 2.0.31 can exit successfully when signed out.

Allow a single hidden status operation on **Check sign-in**. Revalidate the selected executable outside the workspace. Run only `grok whoami --format json` in its installation directory with the launch environment allowlist, no standard input and discarded standard error. The CLI may use its own account and contact xAI. Limit the check to eight seconds and 32 KiB of output. Require success and an explicit boolean `isAuthenticated`. Return unknown otherwise. Keep no raw account details, provider key or persistent status. Use a visible terminal for sign-in and model selection.

A startup probe could use a provider account without a user action. A check based on the exit code could report a false sign-in. Revisit if the vendor changes its output or command. See the [Windows launcher](../../windows/src/agents/grok.rs) and [test procedure](../../windows/AGENTS-TESTS.md).
