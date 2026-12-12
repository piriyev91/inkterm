# Homebrew cask template for the project's own tap (not homebrew/cask; SPEC 11 M6, D116).
# Copy it to Casks/inkterm.rb in the tap repository <GITHUB_USER>/<TAP> and replace the
# placeholders: <GITHUB_USER>, <REPO>, <VERSION> and the sha256 (the value in the release's
# Inkterm-<version>.dmg.sha256 file). See RELEASE.md.
cask "inkterm" do
  version "<VERSION>"
  sha256 "<SHA256_OF_THE_DMG>"

  url "https://github.com/<GITHUB_USER>/<REPO>/releases/download/v#{version}/Inkterm-#{version}.dmg"
  name "Inkterm"
  desc "GPU-rendered terminal emulator with a lamp-lit paper look"
  homepage "https://github.com/<GITHUB_USER>/<REPO>"

  depends_on macos: ">= :sonoma"

  app "Inkterm.app"

  # Paths from the code: config (crates/inkterm-config/src/path.rs), session
  # (crates/inkterm-app/src/layout/session.rs), log (crates/inkterm-app/src/logging.rs),
  # user defaults (D68, bundle id dev.inkterm.Inkterm).
  # A custom $XDG_CONFIG_HOME/inkterm directory is not covered: casks cannot expand environment
  # variables, so the user removes it by hand.
  zap trash: [
    "~/.config/inkterm",
    "~/Library/Application Support/Inkterm",
    "~/Library/Logs/Inkterm",
    "~/Library/Preferences/dev.inkterm.Inkterm.plist",
  ]

  # D116: caveats only. The cask never removes the quarantine attribute (no xattr, no postflight).
  caveats <<~EOS
    Inkterm is ad-hoc signed and not notarized, so macOS Gatekeeper blocks the first launch.
    To allow it:
      1. Start Inkterm once from Applications. macOS refuses to open it.
      2. Open System Settings > Privacy & Security.
      3. Scroll to the Security section, find the message about "Inkterm", and click
         "Open Anyway", then confirm.
    This is needed once per installed version.
  EOS
end
