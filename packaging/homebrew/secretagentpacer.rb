cask "secretagentpacer" do
  version "0.1.0"
  sha256 "REPLACE_WITH_SHA256_FROM_RELEASE_DMG"

  url "https://github.com/earv1/secretagentpacer/releases/download/v#{version}/SecretAgentPacer-#{version}.dmg"
  name "SecretAgentPacer"
  desc "Menu bar burn-down pace graphs for AI coding quotas and resetting API budgets"
  homepage "https://github.com/earv1/secretagentpacer"

  depends_on macos: ">= :sonoma"

  app "SecretAgentPacer.app"
  binary "#{appdir}/SecretAgentPacer.app/Contents/MacOS/SecretAgentPacer", target: "secretagentpacer"

  zap trash: [
    "~/Library/Application Support/SecretAgentPacer",
    "~/.config/secretagentpacer",
  ]
end
