cask "secretagentpacer" do
  version "0.1.0"
  sha256 "d6cbde5531477e999132c5d711470d26c25e30aa7f2fe953147991273c2b4544"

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
    "~/Library/Application Support/SecretAgentPacer",
    "~/.config/secretagentpacer",
  ]
end
