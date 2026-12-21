cask "secretagentpacer" do
  version "0.1.1"
  sha256 "272fd0c82ce2e391eed0c4d5df9e17ed3dc3b2baea5f64e526ce7a2f8d1651e1"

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
