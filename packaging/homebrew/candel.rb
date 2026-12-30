# frozen_string_literal: true

# Local cask for the immutable v6.1.0 release, not a Homebrew gallery listing.
cask "candel" do
  version "6.1.0"
  sha256 "f5da73cbbdd6b55870416215bd1b8bf8037d40585a845b694ece89f8815073af"

  url "https://github.com/MahanYTT/candel/releases/download/v#{version}/Candel-macos-aarch64.dmg",
      verified: "github.com/MahanYTT/candel/"
  name "Candel"
  desc "Desktop charting workspace and command-line tool"
  homepage "https://candel.app/"

  depends_on arch: :arm64
  depends_on macos: ">= :monterey"

  app "Candel.app"
  binary "#{appdir}/Candel.app/Contents/MacOS/candel", target: "candel"
  binary "#{appdir}/Candel.app/Contents/MacOS/candel-desktop", target: "candel-desktop"
end
