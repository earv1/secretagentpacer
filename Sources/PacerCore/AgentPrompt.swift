import CPacerFFI
import Foundation

private struct AgentPromptReq: Encodable {
    let sandboxed: Bool
    let configPath: String
    let scriptsDirPath: String?
    let appBinaryPath: String
    let platform: String
}

/// Generates the ready-to-paste Agent Setup Prompt that users hand to Claude Code, Codex, pi,
/// or any coding agent to wire up their quotas/budgets in SecretAgentPacer.
public enum AgentPrompt {
    public static func render(sandboxed: Bool,
                              configPath: String,
                              scriptsDirPath: String? = nil,
                              appBinaryPath: String = "/Applications/SecretAgentPacer.app/Contents/MacOS/SecretAgentPacer") -> String {
        let req = AgentPromptReq(
            sandboxed: sandboxed,
            configPath: configPath,
            scriptsDirPath: scriptsDirPath,
            appBinaryPath: appBinaryPath,
            platform: sandboxed ? "macOSSandboxed" : "macOSDirect"
        )
        return (try? RustBridge.callJSON(pacer_agent_prompt, req: req)) ?? ""
    }
}
