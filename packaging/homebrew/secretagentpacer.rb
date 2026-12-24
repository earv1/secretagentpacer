cask "secretagentpacer" do
  version "0.2.0"
  sha256 "ed0acae8e0699b072c502cd4e2f468a622bac8dd681e7d015ae894f9628d3d35"

  url "https://github.com/earv1/secretagentpacer/releases/download/v#{version}/SecretAgentPacer-#{version}.dmg"
  name "SecretAgentPacer"
  desc "Menu bar burn-down pace graphs for AI coding quotas and resetting API budgets"
  homepage "https://github.com/earv1/secretagentpacer"

  livecheck do
    url :url
    strategy :github_latest
  end

  depends_on macos: :sonoma

  app "SecretAgentPacer.app"
  binary "#{appdir}/SecretAgentPacer.app/Contents/MacOS/SecretAgentPacer", target: "pacer"

  zap trash: [
    "~/.config/secretagentpacer",
    "~/Library/Application Support/SecretAgentPacer",
  ]
end
