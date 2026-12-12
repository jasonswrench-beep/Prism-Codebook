# Prism Codebook on a Mac

Prism Codebook is built and tested on Windows. Everything needed for a Mac version is here. The signed installer is built on a
hosted Mac, but the program has not yet been run on a Mac.

- `Open Prism Codebook.command`: double-click in the Finder to build the window from this folder and open it.
- `Test Prism Codebook.command`: double-click to run every automatic check: the engine's tests, the interface's type
  check and build, the window's build and the licence list.

Both need Apple's command line tools, Node.js and Rust, and say how to get each one if it is missing. The first time,
macOS may say the file cannot be opened because it is from an unidentified developer: right-click it, choose Open, then
Open again.

The signed installer (`.dmg` for Apple silicon) is built by `.github/workflows/mac.yml` on a hosted Mac from a
release tag, signed with the Developer ID certificate and notarized, as for the other Prism tools. It runs only when
started by hand (Actions, Mac installer, Run workflow) until the four signing secrets it names are added to this
repository.

What differs on a Mac:

- The font list for the PDF codebook reads `/System/Library/Fonts`, `/Library/Fonts` and `~/Library/Fonts`.
- The tests that compare with R find `Rscript` in `/usr/local/bin` or `/opt/homebrew/bin`, or wherever
  `PRISMCODEBOOK_RSCRIPT` says; the Stata test needs `PRISMCODEBOOK_STATA`.
- Nothing else in the engine depends on the operating system.
