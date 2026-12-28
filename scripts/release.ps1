# Run from any directory. Without -Publish, this only builds the installer and updater artifacts.
[CmdletBinding()]
param(
    [switch]$Publish,
    [switch]$InitSigningKey,
    [string]$NotesFile,
    [string]$SigningKeyPath = (Join-Path $env:USERPROFILE '.tauri/agentproxyhub.key')
)

$ErrorActionPreference = 'Stop'
$target = 'x86_64-pc-windows-msvc'
$repository = 'UDisLying/AgentProxyHub'

function Invoke-Checked([string]$Command, [string[]]$Arguments) {
    & $Command @Arguments
    if ($LASTEXITCODE -ne 0) {
        throw "$Command failed with exit code $LASTEXITCODE ($($Arguments -join ' '))."
    }
}

if ($NotesFile) {
    $NotesFile = (Resolve-Path -LiteralPath $NotesFile).Path
}

Push-Location (Split-Path -Parent $PSScriptRoot)
$injectedSigningKey = $false
$injectedSigningPassword = $false
try {
    if ($InitSigningKey) {
        if (Test-Path -LiteralPath $SigningKeyPath -PathType Leaf) {
            throw "Signing key already exists at $SigningKeyPath. Refuse to overwrite."
        }
        $keyDir = Split-Path -Parent $SigningKeyPath
        if ($keyDir -and -not (Test-Path -LiteralPath $keyDir -PathType Container)) {
            New-Item -ItemType Directory -Path $keyDir -Force | Out-Null
        }
        Invoke-Checked 'npm.cmd' @('run', 'tauri', '--', 'signer', 'generate', '-w', $SigningKeyPath)
        $pubPath = "$SigningKeyPath.pub"
        Write-Host ""
        Write-Host "Private key saved to: $SigningKeyPath (DO NOT commit to git; back up offline)."
        if (Test-Path -LiteralPath $pubPath -PathType Leaf) {
            $pubKey = (Get-Content -LiteralPath $pubPath -Raw).Trim()
            Write-Host "Copy the following public key into src-tauri/tauri.conf.json -> plugins.updater.pubkey:"
            Write-Host $pubKey
        }
        return
    }

    $config = Get-Content -LiteralPath 'src-tauri/tauri.conf.json' -Raw | ConvertFrom-Json
    $version = $config.version
    if ($version -cnotmatch '^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$') {
        throw 'Tauri version must be a stable X.Y.Z version.'
    }
    $tag = "v$version"

    $pubkey = $config.plugins.updater.pubkey
    if ([string]::IsNullOrWhiteSpace($pubkey)) {
        throw "src-tauri/tauri.conf.json -> plugins.updater.pubkey is empty. Run './scripts/release.ps1 -InitSigningKey' once and paste the generated public key before building a release."
    }

    if ([string]::IsNullOrWhiteSpace($env:TAURI_SIGNING_PRIVATE_KEY)) {
        if (-not (Test-Path -LiteralPath $SigningKeyPath -PathType Leaf)) {
            throw "Missing updater signing key. Set TAURI_SIGNING_PRIVATE_KEY or run './scripts/release.ps1 -InitSigningKey' to create $SigningKeyPath."
        }
        $env:TAURI_SIGNING_PRIVATE_KEY = (Get-Content -LiteralPath $SigningKeyPath -Raw).Trim()
        $injectedSigningKey = $true
    }

    if ($null -eq $env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD) {
        if ([Environment]::UserInteractive -and -not [Console]::IsInputRedirected) {
            $securePassword = Read-Host -Prompt 'Enter updater signing key password (leave blank if none)' -AsSecureString
            $bstr = [System.Runtime.InteropServices.Marshal]::SecureStringToBSTR($securePassword)
            try {
                $env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD = [System.Runtime.InteropServices.Marshal]::PtrToStringBSTR($bstr)
                $injectedSigningPassword = $true
            } finally {
                [System.Runtime.InteropServices.Marshal]::ZeroFreeBSTR($bstr)
            }
        }
    }

    if ($Publish) {
        if (Invoke-Checked 'git' @('status', '--porcelain')) {
            throw 'Commit all source changes before publishing.'
        }
        $revision = Invoke-Checked 'git' @('rev-parse', 'HEAD')
        $origin = Invoke-Checked 'git' @('remote', 'get-url', '--push', 'origin')
        if ($origin -notmatch '^(https://github\.com/|git@github\.com:|ssh://git@github\.com/)UDisLying/AgentProxyHub(\.git)?/?$') {
            throw "The origin push URL must point to $repository on GitHub."
        }
        Invoke-Checked 'gh' @('auth', 'status', '--hostname', 'github.com')
        $localTag = Invoke-Checked 'git' @('tag', '--list', $tag)
        if ($localTag -and (Invoke-Checked 'git' @('rev-parse', "${tag}^{commit}")) -ne $revision) {
            throw "$tag already points to a different local commit."
        }
    }

    $metadata = Invoke-Checked 'cargo' @('metadata', '--manifest-path', 'src-tauri/Cargo.toml', '--format-version', '1', '--no-deps', '--locked') | ConvertFrom-Json
    $crate = $metadata.packages | Where-Object { $_.name -eq 'agent-proxy-hub' }
    $package = Get-Content -LiteralPath 'package.json' -Raw | ConvertFrom-Json
    $lockVersion = Invoke-Checked 'node' @('-p', "require('./package-lock.json').version")
    if ($package.version -ne $version -or $lockVersion -ne $version -or $crate.version -ne $version) {
        throw 'Use the same version in package.json, package-lock.json, Cargo.toml and tauri.conf.json.'
    }

    # Hashes of the extracted upstream files documented in the sidecar README.
    $sidecarHashes = [ordered]@{
        "mihomo-$target.exe" = '513EC525D782E29E00DD92B25F25623B3811A9B2FC5C51D95E1190BCC7FA0D3C'
        "proxylane-$target.exe" = 'E3654584FFF733C54A7914C07312C8C6D12C88F286E22AB4BB16763CB57DB9E0'
        'ProxyLaneHook32.dll' = '47DA8227A45F971E2D238A8682935399C343513102AFA22D250E75620F5AC0E1'
        'ProxyLaneHook64.dll' = '28DA4C3A2FB65A0CBC9FA036461F57714DCF96A78B812511BDD3E4DCE5E8103C'
    }
    foreach ($file in $sidecarHashes.Keys) {
        $path = "src-tauri/binaries/$file"
        if (-not (Test-Path -LiteralPath $path -PathType Leaf)) {
            throw "Missing $path. See src-tauri/binaries/README.md."
        }
        if ((Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash -ne $sidecarHashes[$file]) {
            throw "Unexpected SHA-256 for $path. See src-tauri/binaries/README.md."
        }
    }

    Invoke-Checked 'npm.cmd' @('ci')
    Invoke-Checked 'node' @('scripts/check-ipc.mjs')
    Invoke-Checked 'node' @('--test', 'scripts/test-stores.mjs')
    Invoke-Checked 'cargo' @('test', '--workspace', '--locked', '--manifest-path', 'src-tauri/Cargo.toml')
    Invoke-Checked 'cargo' @('build', '--release', '--locked', '--target', $target, '--bin', 'aph-updater', '--manifest-path', 'src-tauri/Cargo.toml')
    $helperBuilt = Join-Path $metadata.target_directory "$target/release/aph-updater.exe"
    Copy-Item -LiteralPath $helperBuilt -Destination 'src-tauri/binaries/aph-updater.exe' -Force
    Invoke-Checked 'npm.cmd' @('run', 'tauri', '--', 'build', '--ci', '--target', $target, '--bundles', 'nsis', '--config', 'src-tauri/tauri.bundle.conf.json', '--', '--locked')

    $bundleDirectory = Join-Path $metadata.target_directory "$target/release/bundle/nsis"
    $installer = Get-Item -LiteralPath (Join-Path $bundleDirectory "$($config.productName)_${version}_x64-setup.exe")
    $signatureFile = Get-Item -LiteralPath "$($installer.FullName).sig"
    $checksum = "$($installer.FullName).sha256"
    $hash = (Get-FileHash -LiteralPath $installer.FullName -Algorithm SHA256).Hash.ToLowerInvariant()
    Set-Content -LiteralPath $checksum -Encoding Ascii -Value "$hash  $($installer.Name)"

    $signatureContent = (Get-Content -LiteralPath $signatureFile.FullName -Raw).Trim()
    if ([string]::IsNullOrWhiteSpace($signatureContent)) {
        throw "Updater signature file is empty: $($signatureFile.FullName)"
    }
    $releaseNotes = if ($NotesFile) {
        (Get-Content -LiteralPath $NotesFile -Raw).Trim()
    } else {
        "AgentProxyHub $tag 更新，完整更新日志请查看 GitHub Release。"
    }
    $latestManifestPath = Join-Path $bundleDirectory 'latest.json'
    $manifestObject = [ordered]@{
        version   = $version
        notes     = $releaseNotes
        pub_date  = (Get-Date).ToUniversalTime().ToString('yyyy-MM-ddTHH:mm:ssZ')
        platforms = [ordered]@{
            'windows-x86_64' = [ordered]@{
                signature = $signatureContent
                url       = "https://github.com/$repository/releases/download/$tag/$($installer.Name)"
            }
        }
    }
    $manifestJson = ($manifestObject | ConvertTo-Json -Depth 5) + "`n"
    [System.IO.File]::WriteAllText($latestManifestPath, $manifestJson, [System.Text.UTF8Encoding]::new($false))

    Write-Host "Installer:  $($installer.FullName)"
    Write-Host "Signature:  $($signatureFile.FullName)"
    Write-Host "SHA-256:    $checksum"
    Write-Host "Manifest:   $latestManifestPath"

    if ($Publish) {
        if ((Invoke-Checked 'git' @('rev-parse', 'HEAD')) -ne $revision -or (Invoke-Checked 'git' @('status', '--porcelain'))) {
            throw 'The checked-out revision or working tree changed during the build.'
        }
        if (-not $localTag) {
            Invoke-Checked 'git' @('tag', $tag, $revision)
        }
        Invoke-Checked 'git' @('push', 'origin', "refs/tags/${tag}:refs/tags/$tag")
        $releaseArguments = @(
            'release', 'create', $tag,
            $installer.FullName, $signatureFile.FullName, $checksum, $latestManifestPath,
            '--repo', $repository, '--verify-tag', '--latest', '--title', "AgentProxyHub $tag"
        )
        if ($NotesFile) {
            $releaseArguments += @('--notes-file', $NotesFile)
        } else {
            $releaseArguments += '--generate-notes'
        }
        Invoke-Checked 'gh' $releaseArguments
    }
} finally {
    if ($injectedSigningKey) {
        Remove-Item Env:TAURI_SIGNING_PRIVATE_KEY -ErrorAction SilentlyContinue
    }
    if ($injectedSigningPassword) {
        Remove-Item Env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD -ErrorAction SilentlyContinue
    }
    Pop-Location
}
