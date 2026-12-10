# Builds the interface, the desktop app and the Windows installer, then writes the installer's SHA-256 beside it.
#
#   powershell -ExecutionPolicy Bypass -File app\BUILD-INSTALLER.ps1          an unsigned installer
#   powershell -ExecutionPolicy Bypass -File app\BUILD-INSTALLER.ps1 -Sign    a signed and timestamped installer
#
# BUILD PRISM CODEBOOK INSTALLER.bat in the project folder runs the first form.
#
# It builds only from a commit tagged v<version> with nothing uncommitted, and checks that again after the build, so a
# release tag always names the source its installer came from. It never commits, tags or publishes anything.
#
# Needs Rust, Node.js, Python and, on the first run, a network connection: npm packages, Rust crates and Tauri's
# installer tools (NSIS) are downloaded once. Like the sibling Prism tools, the build runs on CPUs 16 to 31, the
# efficiency cores, because the performance cores of the author's computer are unstable under long builds.
#
# The result is in app\src-tauri\target\release\bundle\nsis: Prism Codebook_<version>_x64-setup.exe, a .sha256.txt, and a
# .source.txt naming the tag and commit.
#
# -Sign uses the suite's signing scripts. OPENSTAGE_SIGN_TOOLS names the folder that holds them (sign_windows.py and
# check_signatures.py); their own header says which settings and sign-in they need. Tauri is given sign_windows.py through
# a temporary configuration in the build folder, so no signing setting goes into the repository. The setup file and every
# program inside it are checked before the SHA-256 is written.

param([switch]$Sign)

$ErrorActionPreference = 'Stop'
if ([Environment]::ProcessorCount -ge 32) {
    [System.Diagnostics.Process]::GetCurrentProcess().ProcessorAffinity = [IntPtr]4294901760
}

$app = Split-Path -Parent $MyInvocation.MyCommand.Path
$root = Split-Path -Parent $app
$version = (Get-Content (Join-Path $app 'src-tauri\tauri.conf.json') -Raw | ConvertFrom-Json).version

function Get-BuildCommit {
    $pending = git -C $root status --porcelain
    if ($LASTEXITCODE) { throw 'git is needed to check what the build is made from' }
    if ($pending) { throw "There are changes not committed. Commit everything and tag the commit before building:`n$($pending -join "`n")" }
    if (@(git -C $root tag --points-at HEAD) -notcontains "v$version") { throw "This commit is not tagged v$version. Tag it before building, so the tag points at this build." }
    if ((git -C $root describe --exact-match --tags HEAD) -ne "v$version") { throw "This commit has another tag besides v$version, so git does not name it v$version." }
    git -C $root rev-parse HEAD
}
$commit = Get-BuildCommit
"Building v$version (commit $commit)"

foreach ($f in 'Cargo.toml', 'app\src-tauri\Cargo.toml') {
    $v = (Select-String -Path (Join-Path $root $f) -Pattern '^version = "(.+)"').Matches[0].Groups[1].Value
    if ($v -ne $version) { throw "$f says version $v, but tauri.conf.json says $version" }
}

# Rust writes the place of every error message into the program as a full path. These leave out the builder's folders,
# and so the Windows account's name. The character 31 separates the flags, in case a folder has spaces in its name.
$remap = @("--remap-path-prefix=$env:USERPROFILE=/user", "--remap-path-prefix=$root=/prismcodebook")
$env:CARGO_ENCODED_RUSTFLAGS = (@($env:CARGO_ENCODED_RUSTFLAGS) + $remap | Where-Object { $_ }) -join [string][char]31

$python = (Get-Command python -ErrorAction SilentlyContinue).Source
if (-not $python) { throw 'python was not found; the licence check needs it' }

$config = @()
if ($Sign) {
    $tools = $env:OPENSTAGE_SIGN_TOOLS
    if (-not $tools -or -not (Test-Path (Join-Path $tools 'sign_windows.py'))) { throw 'OPENSTAGE_SIGN_TOOLS must name the folder that holds the suite''s sign_windows.py and check_signatures.py' }
    if (-not $env:OPENSTAGE_SIGN_PUBLISHER) { throw 'OPENSTAGE_SIGN_PUBLISHER is not set: it names the signer the build must see on every file' }
    & $python (Join-Path $tools 'sign_windows.py') --ready
    if ($LASTEXITCODE) { throw 'signing cannot start: see what is missing above' }
    $signDir = Join-Path $app 'src-tauri\target\signing'
    New-Item -ItemType Directory -Force $signDir | Out-Null
    $signConfig = Join-Path $signDir 'tauri.sign.conf.json'
    @{ bundle = @{ windows = @{ signCommand = @{ cmd = $python; args = @((Join-Path $tools 'sign_windows.py'), '--description', 'Prism Codebook', '%1') } } } } |
        ConvertTo-Json -Depth 8 | Out-File -Encoding ascii $signConfig
    $config = @('--config', $signConfig)
}

Set-Location (Join-Path $app 'ui')
npm ci --no-audit --no-fund
if ($LASTEXITCODE) { throw 'the interface''s packages could not be installed' }

Set-Location $root
& $python 'tools\third_party.py' --check
if ($LASTEXITCODE) { throw 'the licence list needs a look (see above)' }

# An installer left from an earlier build must not be taken for this one.
$setup = Join-Path $app "src-tauri\target\release\bundle\nsis\Prism Codebook_${version}_x64-setup.exe"
foreach ($f in $setup, "$setup.sha256.txt", "$setup.source.txt") { if (Test-Path $f) { Remove-Item $f } }

Set-Location (Join-Path $app 'src-tauri')
& '..\ui\node_modules\.bin\tauri.cmd' build --ci @config '--' --locked
if ($LASTEXITCODE -or -not (Test-Path $setup)) { throw 'the installer did not build' }

if ((Get-BuildCommit) -ne $commit) { throw 'The commit changed while the installer was built, so this build is not the tagged commit. Do not use it.' }

# The program must not carry the builder's profile folder.
$bytes = [IO.File]::ReadAllBytes((Join-Path $app 'src-tauri\target\release\prismcodebook-app.exe'))
foreach ($text in [Text.Encoding]::ASCII.GetString($bytes), [Text.Encoding]::Unicode.GetString($bytes)) {
    foreach ($needle in "\Users\$env:USERNAME\", "/Users/$env:USERNAME/") {
        if ($text.IndexOf($needle, [StringComparison]::OrdinalIgnoreCase) -ge 0) { throw "The program contains the builder's profile folder ($needle). Do not use this build." }
    }
}

if ($Sign) {
    & $python (Join-Path $tools 'check_signatures.py') $setup
    if ($LASTEXITCODE) { throw 'the installer was built, but it is not signed as it should be (see above)' }
}
$hash = (Get-FileHash $setup -Algorithm SHA256).Hash.ToLower()
"$hash  $(Split-Path -Leaf $setup)" | Out-File -Encoding ascii "$setup.sha256.txt"
"Built from tag v$version, commit $commit" | Out-File -Encoding ascii "$setup.source.txt"
"Built $setup"
"SHA-256 $hash"
if (-not $Sign) { 'This installer is not signed.' }
