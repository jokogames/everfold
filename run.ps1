# Everfold: builds and runs it, in release unless told otherwise. Linux and macOS: run.sh.
#
#   ./run.ps1                         build, start a local server, play
#   ./run.ps1 -SkipBuild -Clients 2   two windows on the same galaxy, already built
#   ./run.ps1 -Online                 play on jokogames.com
#   ./run.ps1 -ServerOnly --bots 50   only the server, with 50 bots
#   ./run.ps1 -Web                    play in the browser
#   ./run.ps1 -Test -Jobs 1           the tests, one at a time
#
# Options, the same in every Joko Games project:
#   -Release       the release build (the default)
#   -Trial         nearly as fast as the release, and much quicker to build again after a change
#   -Debug         the debug build: quicker to rebuild, and it keeps its console
#   -Test          run the tests and stop (debug build unless -Release is given); the rest of the
#                  line goes to cargo test: ./run.ps1 -Test some_name
#   -Check         run the checks of the CI, format and clippy, and stop
#   -Build         build and stop
#   -SkipBuild     use what is already built
#   -ServerOnly    only the server, in this window; the rest of the line goes to it
#   -Online        the game alone, on the jokogames.com server
#   -Clients N     N windows of the game at once
#   -Web           the browser version, served on http://localhost:8000/
#   -Solo          with -Web: the game played alone, without a server, as on itch.io
#   -NoOpen        with -Web: do not open the browser
#   -Data DIR      the galaxy of the local server is the one in DIR (data by default)
#   -Jobs N        build and test with N jobs at most, to spare the machine
#   -Help          this text
#
# Anything else goes to the program.
# The server logs to target/server.log and target/server.err.log; one already listening is reused.
# What the game says, and with what code it closed, is in target/client.log.

# No param() block on purpose: PowerShell would try to bind options such as `--lang` as its own
# parameters and fail. Everything arrives in $args, and the script's own options are picked out.
$ErrorActionPreference = 'Stop'

$release = $true
$trial = $false
$profileGiven = $false
$test = $false
$check = $false
$buildOnly = $false
$skipBuild = $false
$serverOnly = $false
$online = $false
$clients = 1
$web = $false
$solo = $false
$open = $true
$jobs = 0
$data = ''
$rest = @()

function Read-Number($name, $value) {
    if ("$value" -notmatch '^[1-9][0-9]*$') { throw "$name needs a number" }
    return [int]$value
}

for ($i = 0; $i -lt $args.Count; $i++) {
    $arg = $args[$i]
    # -SkipBuild and --skip-build are the same option.
    $name = if ("$arg" -match '^--?([A-Za-z][A-Za-z-]*)$') { $Matches[1].Replace('-', '').ToLower() } else { '' }
    switch -Exact ($name) {
        'release'    { $release = $true; $trial = $false; $profileGiven = $true }
        'trial'      { $release = $true; $trial = $true; $profileGiven = $true }
        'debug'      { $release = $false; $trial = $false; $profileGiven = $true }
        'test'       { $test = $true }
        'check'      { $check = $true }
        'build'      { $buildOnly = $true }
        'skipbuild'  { $skipBuild = $true }
        'serveronly' { $serverOnly = $true }
        'online'     { $online = $true }
        'clients'    { $i++; $clients = Read-Number $arg $args[$i] }
        'web'        { $web = $true }
        'solo'       { $web = $true; $solo = $true }
        'noopen'     { $open = $false }
        'data'       { $i++; $data = "$($args[$i])"; if (-not $data) { throw "$arg needs a folder" } }
        'jobs'       { $i++; $jobs = Read-Number $arg $args[$i] }
        { $_ -in 'help', 'h' } {
            foreach ($line in Get-Content $PSCommandPath) {
                if ($line -notmatch '^#') { break }
                $line -replace '^# ?', ''
            }
            exit 0
        }
        default {
            # The programs take --options: a lone dash is a mistyped option of this script.
            if ("$arg" -match '^-[A-Za-z]{2}') { throw "unknown option $arg (-Help lists them)" }
            $rest += $arg
        }
    }
}

function Say($text) { Write-Host "==> $text" -ForegroundColor Cyan }

function Invoke-Cargo {
    Say "cargo $args"
    & cargo @args
    if ($LASTEXITCODE -ne 0) { throw "cargo $($args[0]) failed" }
}

$started = @()

# Start-Process joins its arguments with spaces and quotes nothing.
function Start-Background($exe, $arguments, $options = @{}) {
    $line = @($arguments | ForEach-Object { if ("$_" -match '\s|^$') { "`"$_`"" } else { "$_" } })
    if ($line.Count) { $options.ArgumentList = $line }
    $process = Start-Process -FilePath $exe -PassThru @options
    $script:started += $process
    return $process
}

function Test-Listening($port) {
    return [bool](Get-NetTCPConnection -State Listen -LocalPort $port -ErrorAction SilentlyContinue)
}

function Wait-Listening($process, $port, $what) {
    $deadline = (Get-Date).AddSeconds(20)
    while (-not (Test-Listening $port)) {
        if ($process.HasExited) { throw "$what stopped at once" }
        if ((Get-Date) -gt $deadline) { throw "$what never listened on port $port" }
        Start-Sleep -Milliseconds 150
    }
}

# The game's own server, in the background until this script ends.
function Start-Server {
    if (Test-Listening $port) {
        Say "a server already listens on port $port, using it"
        return
    }
    if (-not (Test-Path $serverExe)) { throw "$serverExe is missing: run without -SkipBuild" }
    Say 'starting the server, logging to target/server.log'
    $server = Start-Background $serverExe @(if ($data) { '--data', $data }) @{
        NoNewWindow            = $true
        RedirectStandardOutput = 'target/server.log'
        RedirectStandardError  = 'target/server.err.log'
    }
    Wait-Listening $server $port 'the server (see target/server.log and target/server.err.log)'
}

$profileDir = if ($trial) { 'trial' } elseif ($release) { 'release' } else { 'debug' }
$releaseArg = @(if ($trial) { '--profile', 'trial' } elseif ($release) { '--release' })
$exe = "target/$profileDir/mmo-client.exe"
$serverExe = "target/$profileDir/everfold-server.exe"
$port = 7777

$oldJobs = $env:CARGO_BUILD_JOBS
$oldThreads = $env:RUST_TEST_THREADS
$oldBuildDir = $env:CARGO_BUILD_BUILD_DIR
Push-Location $PSScriptRoot
try {
    if ($jobs) {
        $env:CARGO_BUILD_JOBS = $jobs
        $env:RUST_TEST_THREADS = $jobs
    }
    # Another worktree of the repository works in the main one's target: Bevy is compiled once for
    # all. What is run still goes to the worktree's own target.
    if (-not $oldBuildDir -and (Test-Path .git -PathType Leaf)) {
        $common = git rev-parse --path-format=absolute --git-common-dir
        if ($common) { $env:CARGO_BUILD_BUILD_DIR = Join-Path (Split-Path $common) 'target' }
    }

    if ($check -or $test) {
        if ($check) {
            Invoke-Cargo fmt --all --check
            Invoke-Cargo clippy --workspace --all-targets '--' -D warnings
        }
        if ($test) {
            $testRelease = @(if ($profileGiven) { $releaseArg })
            Invoke-Cargo test --workspace @testRelease @rest
        }
        return
    }

    if ($web) {
        $webProfile = if ($release) { 'web' } else { 'dev' }
        $webDir = if ($release) { 'web' } else { 'debug' }
        $site = Join-Path $PSScriptRoot $(if ($solo) { 'target/run-web-solo' } else { 'target/run-web' })
        $soloArg = @(if ($solo) { '--features', 'solo' })
        if (-not $skipBuild) {
            # wasm-bindgen must be the exact version of the crate.
            $version = [regex]::Match([IO.File]::ReadAllText("$PSScriptRoot/Cargo.lock"),
                'name = "wasm-bindgen"\r?\nversion = "([^"]+)"').Groups[1].Value
            $installed = if (Get-Command wasm-bindgen -ErrorAction SilentlyContinue) { (wasm-bindgen --version).Split(' ')[1] }
            if ($installed -ne $version) {
                throw "wasm-bindgen $version is needed: cargo install wasm-bindgen-cli --version $version --locked"
            }
            Invoke-Cargo build --profile $webProfile --target wasm32-unknown-unknown -p mmo-client @soloArg
            if (Test-Path $site) { Remove-Item -Recurse -Force $site }
            New-Item -ItemType Directory $site | Out-Null
            Copy-Item -Recurse 'crates/client/web/*' $site
            # The site's shared script only exists on jokogames.com.
            $page = [IO.File]::ReadAllText("$site/index.html").Replace('"/shared/', '"https://jokogames.com/shared/')
            # Alone, the page has nothing of the site around it (deploy/web-solo.sh does the same for itch.io).
            if ($solo) { $page = $page -replace '(?m)^.*href="\.\./.*\r?\n', '' }
            [IO.File]::WriteAllText("$site/index.html", $page)
            wasm-bindgen --target web --no-typescript --out-dir $site --out-name mmo-client `
                "target/wasm32-unknown-unknown/$webDir/mmo-client.wasm"
            if ($LASTEXITCODE -ne 0) { throw 'wasm-bindgen failed' }
        }
        if (-not ($skipBuild -or $online -or $solo)) { Invoke-Cargo build @releaseArg --workspace }
        if ($buildOnly) { return }
        if (-not (Test-Path "$site/index.html")) { throw "$site is missing: run without -SkipBuild" }
        if (Test-Listening 8000) { throw 'port 8000 is already taken' }
        $python = Get-Command python3, python, py -ErrorAction SilentlyContinue | Select-Object -First 1
        if (-not $python) { throw 'Python is needed to serve the page' }

        $url = 'http://localhost:8000/?server=ws://127.0.0.1:7777/ws'
        if ($solo) { $url = 'http://localhost:8000/' }
        elseif ($online) { $url = 'http://localhost:8000/?server=wss://jokogames.com/everfold/play/ws' }
        else { Start-Server }
        $pages = Start-Background $python.Source @('-m', 'http.server', '8000', '--bind', '127.0.0.1', '--directory', $site) @{ NoNewWindow = $true }
        Wait-Listening $pages 8000 'the web server'
        Say "$url (Ctrl+C to stop)"
        if ($open) { Start-Process $url }
        # In short waits, so that Ctrl+C is heard.
        while (-not $pages.WaitForExit(300)) { }
        return
    }

    if (-not $skipBuild) {
        # The whole workspace at once: naming one crate changes the unified features and rebuilds Bevy.
        # The linker that comes with Rust is quicker; only for trials.
        $linker = $env:CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_LINKER
        if ($trial) { $env:CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_LINKER = 'rust-lld.exe' }
        try { Invoke-Cargo build @releaseArg --workspace }
        finally { $env:CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_LINKER = $linker }
    }
    if ($buildOnly) { return }

    if ($serverOnly) {
        if (-not (Test-Path $serverExe)) { throw "$serverExe is missing: run without -SkipBuild" }
        Say 'running the server (Ctrl+C to stop)'
        if ($data) { $rest = @('--data', $data) + $rest }
        & $serverExe @rest
        exit $LASTEXITCODE
    }
    if (-not (Test-Path $exe)) { throw "$exe is missing: run without -SkipBuild" }

    if ($online) { $rest = @('--server', 'wss://jokogames.com/everfold/play/ws') + $rest }
    elseif ($rest -notcontains '--server') {
        Start-Server
        $rest = @('--server', 'ws://127.0.0.1:7777/ws') + $rest
    }

    for ($n = 2; $n -le $clients; $n++) {
        Say "starting window $n"
        Start-Background $exe $rest | Out-Null
    }

    Say "running $exe"
    # Piped, so PowerShell waits: a release build can be a Windows program without a console, which
    # `&` alone starts and leaves at once.
    # What it says goes to target/client.log too: without a console, its errors would be lost. (Windows
    # PowerShell takes a line of the error output for an error of its own: hence Continue.)
    $env:RUST_BACKTRACE = '1'
    $ErrorActionPreference = 'Continue'
    & $exe @rest 2>&1 | ForEach-Object { "$_" } | Tee-Object -FilePath target/client.log | Out-Default
    $code = $LASTEXITCODE
    "closed with code $code (0x{0:X8}) at {1:HH:mm:ss}" -f $code, (Get-Date) | Tee-Object -FilePath target/client.log -Append
    exit $code
}
finally {
    foreach ($process in $started) {
        # With what it started itself: `python` may be a launcher.
        if (-not $process.HasExited) { try { taskkill /PID $process.Id /T /F 2>&1 | Out-Null } catch { } }
    }
    $env:CARGO_BUILD_JOBS = $oldJobs
    $env:RUST_TEST_THREADS = $oldThreads
    $env:CARGO_BUILD_BUILD_DIR = $oldBuildDir
    Pop-Location
}
