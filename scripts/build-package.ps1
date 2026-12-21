[CmdletBinding()]
param([string]$Version = "", [switch]$DebugTools)

$ErrorActionPreference = "Stop"
$ProgressPreference = "SilentlyContinue"
$Root = (Resolve-Path (Join-Path $PSScriptRoot "..")).Path

$CargoArgs = @("build", "--release", "--locked")
if ($DebugTools) { $CargoArgs += @("--features", "debug-tools") }

if (-not $Version) {
    $cargo = Get-Content -LiteralPath (Join-Path $Root "server\Cargo.toml") -Raw
    if ($cargo -notmatch '(?m)^version\s*=\s*"([^"]+)"') { throw "Could not read server version from Cargo.toml." }
    $Version = $Matches[1]
}
if ($Version -notmatch '^[0-9A-Za-z][0-9A-Za-z.+-]*$') { throw "Invalid release version: $Version" }
# MSI ProductVersion is numeric X.Y.Z only, so a prerelease suffix (e.g. 1.0.0-rc.7) is dropped.
$MsiVersion = if ($Version -match '^(\d+\.\d+\.\d+)') { $Matches[1] } else { throw "Version $Version has no numeric X.Y.Z prefix for the MSI PackageVersion." }

$CargoManifest = Join-Path $Root "server\Cargo.toml"
$Dist = Join-Path $Root "dist"
$WixProjDir = Join-Path $Root "installer\wix"

$WixCommand = Get-Command "wix" -ErrorAction SilentlyContinue
if (-not $WixCommand) { $WixCommand = Get-Command "wix.exe" -ErrorAction SilentlyContinue }
if (-not $WixCommand) { throw "WiX toolset (wix) was not found. Install the .NET SDK and run 'dotnet tool install --global wix', then add the UI and Util extensions." }
if (-not (Test-Path -LiteralPath (Join-Path $WixProjDir "Product.wxs") -PathType Leaf)) { throw "The WiX project installer\wix\Product.wxs is missing." }

# Build a native server and MSI for every supported architecture. Only the host architecture's
# binary can be executed for the version/self-test smoke checks; the others are cross-compiled and
# packaged but not run on this machine.
$HostArch = switch ([System.Runtime.InteropServices.RuntimeInformation]::OSArchitecture) {
    "Arm64" { "arm64" }
    default { "x64" }
}
$Architectures = @(
    @{ Name = "x64";   Target = "x86_64-pc-windows-msvc";  WixArch = "x64" },
    @{ Name = "arm64"; Target = "aarch64-pc-windows-msvc"; WixArch = "arm64" }
)
# Prepare one shared staging folder. The architecture-independent payload (Custom App and docs) is
# copied once; only MemorySentry.exe is replaced per architecture before each MSI build.
$Stage = Join-Path $Dist "stage"
New-Item -ItemType Directory -Path $Dist -Force | Out-Null
if (Test-Path -LiteralPath $Stage) { Remove-Item -LiteralPath $Stage -Recurse -Force }
# A failed architecture must not leave a previous run's MSI with the same name next to the new one.
# Only this flavor's MSIs go: a debug build must not wipe the normal ones, or vice versa.
Get-ChildItem -Path $Dist -Filter "MemorySentryForSpicetify-*.msi" -ErrorAction SilentlyContinue |
    Where-Object { ($_.Name -match '-debug-(x64|arm64)\.msi$') -eq $DebugTools.IsPresent } |
    Remove-Item -Force
# Build the TypeScript Custom App first; only its bundle, manifest and stylesheet ship.
$NpmCommand = Get-Command "npm" -ErrorAction SilentlyContinue
if (-not $NpmCommand) { $NpmCommand = Get-Command "npm.cmd" -ErrorAction SilentlyContinue }
if (-not $NpmCommand) { throw "npm was not found. Install Node.js 22+ to build the Custom App." }
Push-Location (Join-Path $Root "app")
try {
    & $NpmCommand.Source ci --ignore-scripts
    if ($LASTEXITCODE -ne 0) { throw "npm ci for the Custom App failed with exit code $LASTEXITCODE." }
    & $NpmCommand.Source run build
    if ($LASTEXITCODE -ne 0) { throw "Custom App build failed with exit code $LASTEXITCODE." }
} finally { Pop-Location }
New-Item -ItemType Directory -Path (Join-Path $Stage "app") -Force | Out-Null
New-Item -ItemType Directory -Path (Join-Path $Stage "docs") -Force | Out-Null
foreach ($appFile in @("index.js", "manifest.json", "style.css")) {
    $source = Join-Path $Root ("app\" + $appFile)
    if (-not (Test-Path -LiteralPath $source -PathType Leaf)) { throw "Custom App file $appFile is missing after the build." }
    Copy-Item -LiteralPath $source -Destination (Join-Path $Stage "app") -Force
}
Copy-Item -LiteralPath (Join-Path $Root "LICENSE") -Destination $Stage -Force
Copy-Item -LiteralPath (Join-Path $Root "THIRD-PARTY-NOTICES.txt") -Destination $Stage -Force
foreach ($doc in @("INSTALLATION.md", "TROUBLESHOOTING.md", "SERVER.md")) {
    Copy-Item -LiteralPath (Join-Path $Root ("docs\" + $doc)) -Destination (Join-Path $Stage "docs") -Force
}

$buildErrors = @()
foreach ($arch in $Architectures) {
    $Name = $arch.Name
    try {
        Write-Host ("Building native " + $Name + " server...")
        & cargo @CargoArgs --manifest-path $CargoManifest --target $arch.Target
        if ($LASTEXITCODE -ne 0) { throw "Rust release build for " + $Name + " failed with exit code $LASTEXITCODE." }

        $Binary = Join-Path $Root ("server\target\" + $arch.Target + "\release\memory-sentry-server.exe")
        if (-not (Test-Path -LiteralPath $Binary -PathType Leaf)) {
            throw "Compiled " + $Name + " server not found at $Binary."
        }

        # Only the host architecture's binary can run here, so the smoke checks are skipped otherwise.
        if ($Name -eq $HostArch) {
            $VersionOutput = & $Binary "--version" 2>&1
            $ExpectedVersion = if ($DebugTools) { $Version + "+debug" } else { $Version }
            if ($LASTEXITCODE -ne 0 -or ($VersionOutput -join " ") -notmatch [regex]::Escape($ExpectedVersion) -or (-not $DebugTools -and ($VersionOutput -join " ") -match "\+debug")) {
                throw "Compiled " + $Name + " binary version does not match package version $ExpectedVersion."
            }
            & $Binary "--self-test"
            if ($LASTEXITCODE -ne 0) { throw "The " + $Name + " binary self-test failed." }
            # Only debug builds accept Windows Server; shipped builds reject
            # it, so only check the OS with -DebugTools.
            if ($DebugTools) {
                & $Binary "--check-os"
                if ($LASTEXITCODE -ne 0) { throw "The debug " + $Name + " binary rejected this OS." }
            }
        }

        Copy-Item -LiteralPath $Binary -Destination (Join-Path $Stage "MemorySentry.exe") -Force

        $Suffix = if ($DebugTools) { "-debug" } else { "" }
        $Msi = Join-Path $Dist ("MemorySentryForSpicetify-" + $Version + $Suffix + "-" + $Name + ".msi")
        Push-Location $WixProjDir
        try {
            & $WixCommand.Source build -ext WixToolset.UI.wixext -ext WixToolset.Util.wixext -d "MssMsiVersion=$MsiVersion" -arch $arch.WixArch -o $Msi "Product.wxs"
            if ($LASTEXITCODE -ne 0) { throw "WiX MSI build for " + $Name + " failed with exit code $LASTEXITCODE." }
        } finally { Pop-Location }
        if (-not (Test-Path -LiteralPath $Msi -PathType Leaf)) { throw "WiX completed without producing $Msi." }
        $Label = if ($DebugTools) { "Debug installer" } else { "Official installer" }
        Write-Host ($Label + " (" + $Name + "): " + $Msi)
    } catch {
        $buildErrors += "${Name}: $_"
        Write-Warning ("Build failed for " + $Name + ": " + $_)
    }
}
if ($buildErrors.Count -gt 0) {
    throw "Build failures: " + ($buildErrors -join "; ")
}
