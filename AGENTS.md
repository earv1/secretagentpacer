# AGENTS.md — working rules for AI agents in SecretAgentPacer

- **Use a separate `--config` instance for local testing.** Never mutate the primary `~/.config/secretagentpacer/config.json` when testing builds, onboarding, config reloads, or the Agent Setup Prompt. Create an isolated test config and launch a separate instance against it:
  ```sh
  pacer --config ~/.config/secretagentpacer-test/config.json --init-config --force
  /Applications/SecretAgentPacer.app/Contents/MacOS/SecretAgentPacer --config ~/.config/secretagentpacer-test/config.json
  ```
  Stop the extra test instance and remove its temporary config directory when finished. (Note: `history.json` is automatically isolated alongside custom `--config` / `SECRETAGENTPACER_CONFIG` files rather than sharing the default app support directory.)
- **Relaunch after local installs.** After rebuilding and installing `/Applications/SecretAgentPacer.app` (e.g. `scripts/install.sh`), restart the running app so the updated build is active.
- **No inline secrets & CLI-first setup.** Never write raw API keys, Bearer tokens, cookies, or JWTs into configs, tests, or docs. The Agent Setup Prompt (`crates/pacer-core/src/agent_prompt.rs`, `docs/SETUP_PROMPT.md`) must prefer supported provider usage CLIs and never scrape credentials, browser cookies, or desktop-app databases.
- **Public identity & license.** Public source is `GPL-3.0-only` (`LICENSE`) with enforced `CLA.md`. Keep all public text, docs, commits, and bundle metadata strictly under `earv1`.
