cask "secretagentpacer" do
  version "0.1.2"
  sha256 "15ad4379f4368942b6faa34a15bb243821afe0ffd71e889bfb7cc1f98612b961"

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
