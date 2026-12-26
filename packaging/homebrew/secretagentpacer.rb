cask "secretagentpacer" do
  version "0.2.1"
  sha256 "a78541f006d335c4ecd8dc7a9232457c6d1935781e27a20292c932bba76af6d2"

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
