#!/bin/bash
# Double-click in the Finder to build Prism Codebook from this folder and open it (the Mac version of
# "RUN PRISM CODEBOOK.bat"). Needs Apple's command line tools, Node.js and Rust; it says how to get each one if missing.
cd "$(dirname "$0")/.." || exit 1
finish() { echo; read -n 1 -s -r -p "Press any key to close this window."; echo; exit "$1"; }
echo "Prism Codebook: build and open from this folder."
echo
if ! xcode-select -p >/dev/null 2>&1; then
  echo "Apple's command line tools are not installed. A window will ask to install them: say Install, wait for it to finish, then double-click this again."
  xcode-select --install >/dev/null 2>&1
  finish 1
fi
command -v node >/dev/null 2>&1 || { echo "Node.js is not installed. Get the macOS installer from nodejs.org, then double-click this again."; finish 1; }
[ -x "$HOME/.cargo/bin/cargo" ] && export PATH="$HOME/.cargo/bin:$PATH"
command -v cargo >/dev/null 2>&1 || { echo "Rust is not installed. Get it from rustup.rs (it shows one line to paste in Terminal), then double-click this again."; finish 1; }
cd app/ui || finish 1
echo "Step 1 of 2: getting what the interface needs. This takes a few minutes the first time."
[ -d node_modules ] || npm ci --no-audit --no-fund || { echo; echo "THAT DID NOT WORK. Copy the text above and send it to the AI assistant."; finish 1; }
echo
echo "Step 2 of 2: opening Prism Codebook. The first time compiles the window, which takes several minutes. Close its window to finish."
cd ../src-tauri || finish 1
../ui/node_modules/.bin/tauri dev
finish $?
