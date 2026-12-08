#!/bin/bash
# Double-click in the Finder to run every automatic check of Prism Codebook on this Mac (the Mac version of
# "TEST PRISM CODEBOOK.bat"): the engine's tests, the interface's type check and build, the window's build check and
# the licence list. Nothing in the project is changed. Needs Apple's command line tools, Node.js, Rust and Python 3.
cd "$(dirname "$0")/.." || exit 1
finish() { echo; read -n 1 -s -r -p "Press any key to close this window."; echo; exit "$1"; }
echo "Prism Codebook: run all the checks on this Mac."
echo
if ! xcode-select -p >/dev/null 2>&1; then
  echo "Apple's command line tools are not installed. A window will ask to install them: say Install, wait for it to finish, then double-click this again."
  xcode-select --install >/dev/null 2>&1
  finish 1
fi
command -v node >/dev/null 2>&1 || { echo "Node.js is not installed. Get the macOS installer from nodejs.org, then double-click this again."; finish 1; }
[ -x "$HOME/.cargo/bin/cargo" ] && export PATH="$HOME/.cargo/bin:$PATH"
command -v cargo >/dev/null 2>&1 || { echo "Rust is not installed. Get it from rustup.rs (it shows one line to paste in Terminal), then double-click this again."; finish 1; }
# R and Stata are found when they are installed in their usual Mac places, so the tests that compare with them run too.
[ -z "$PRISMCODEBOOK_RSCRIPT" ] && [ -x /usr/local/bin/Rscript ] && export PRISMCODEBOOK_RSCRIPT=/usr/local/bin/Rscript
[ -z "$PRISMCODEBOOK_RSCRIPT" ] && [ -x /opt/homebrew/bin/Rscript ] && export PRISMCODEBOOK_RSCRIPT=/opt/homebrew/bin/Rscript
failed=""
echo "Step 1 of 4: the engine's tests."
cargo test --workspace || failed="$failed engine"
echo
echo "Step 2 of 4: the interface's type check and build."
(cd app/ui && { [ -d node_modules ] || npm ci --no-audit --no-fund; } && npm run build) || failed="$failed interface"
echo
echo "Step 3 of 4: the window compiles on this Mac (the first time takes several minutes)."
(cd app/src-tauri && cargo build) || failed="$failed window"
echo
echo "Step 4 of 4: the licences of everything that ships."
python3 tools/third_party.py --check || failed="$failed licences"
echo
if [ -n "$failed" ]; then
  echo "SOME CHECKS FAILED:$failed. Copy the text above and send it to the AI assistant."
  finish 1
fi
echo "ALL GOOD. Every check passed on this Mac."
finish 0
