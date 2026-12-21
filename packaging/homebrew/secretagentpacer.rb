cask "secretagentpacer" do
  version "0.1.3"
  sha256 "dfe26158893260b2d6b687b0116f8b6cb98fc8f459744a011db67ec09a9cd4cb"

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
