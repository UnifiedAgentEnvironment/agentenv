<#
Install or update AgentEnv from a GitHub Release in Windows PowerShell or PowerShell 7.
Examples: ./install.ps1 ; ./install.ps1 2.4 ; ./install.ps1 -Tag 2.4
#>
param(
    [Parameter(Position = 0)] [string] $Tag = 'latest',
    [string] $BuildRun,
    [string] $InstallDir,
    [switch] $NoShellIntegration,
    [int] $ParentPid = 0,
    [switch] $CleanupSelf
)

$ErrorActionPreference = 'Stop'
$operation = if ($env:AGENTENV_INSTALL_OPERATION -eq 'UPGRADE') { 'UPGRADE' } else { 'INSTALL' }
$reportQuiet = $env:AGENTENV_INSTALL_QUIET -eq '1'
$green = ''; $cyan = ''; $muted = ''; $bold = ''; $reset = ''
if ($null -eq $env:NO_COLOR -and ((-not [Console]::IsOutputRedirected) -or ($env:CLICOLOR_FORCE -and $env:CLICOLOR_FORCE -ne '0')) -and $env:TERM -ne 'dumb') {
    $escape = [char]27
    $green = "${escape}[1;38;2;163;230;53m"
    $cyan = "${escape}[1;38;2;45;168;179m"
    $muted = "${escape}[2m"
    $bold = "${escape}[1m"
    $reset = "${escape}[0m"
}
function Write-ReportLine([string] $Line) {
    if (-not $reportQuiet) { Write-Host $Line }
}
function Write-ReportStep([string] $Step) {
    Write-ReportLine "  ${green}✓${reset}  $Step"
}
function Get-ReportWidth {
    try { if (-not [Console]::IsOutputRedirected -and [Console]::WindowWidth -gt 0) { return [Console]::WindowWidth } } catch {}
    $columns = 0
    if ([int]::TryParse($env:COLUMNS, [ref]$columns) -and $columns -gt 0) { return $columns }
    return 80
}
function Get-ReportRule { return ('─' * (Get-ReportWidth)) }
function Wait-ReportClose {
    if ($operation -eq 'UPGRADE' -and -not $reportQuiet -and -not [Console]::IsInputRedirected -and -not [Console]::IsOutputRedirected -and -not [Console]::IsErrorRedirected) {
        Write-Host ''
        Write-Host '  Finished. Press Enter to close.'
        do { $key = [Console]::ReadKey($true) } until ($key.Key -eq [ConsoleKey]::Enter)
    }
}
trap {
    [Console]::Error.WriteLine("  ✗  $operation failed`n`n  Reason      $($_.Exception.Message)")
    Wait-ReportClose
    exit 1
}
$versionLabel = if ($env:AGENTENV_PREVIOUS_VERSION) { $env:AGENTENV_PREVIOUS_VERSION } else { $Tag }
$left = ">_ │  agentenv  ·  version: $versionLabel"
$gap = [Math]::Max(0, (Get-ReportWidth) - $left.Length - $operation.Length)
Write-ReportLine "${green}>_${reset} │  ${bold}agentenv${reset}${muted}  ·  version: $versionLabel${reset}$(' ' * $gap)${cyan}$operation${reset}"
Write-ReportLine "${green}$(Get-ReportRule)${reset}"
Write-ReportLine ''
if ($Tag -notmatch '^[A-Za-z0-9][A-Za-z0-9._-]*$') {
    throw "Invalid release tag: $Tag"
}
if ($PSBoundParameters.ContainsKey('BuildRun')) {
    if ($BuildRun -notmatch '^\d+$') { throw 'GitHub Actions build ID must contain only digits.' }
    if ($PSBoundParameters.ContainsKey('Tag')) { throw 'Provide either -Tag or -BuildRun, not both.' }
}

$windows = [System.Runtime.InteropServices.RuntimeInformation]::IsOSPlatform(
    [System.Runtime.InteropServices.OSPlatform]::Windows
)
$mac = [System.Runtime.InteropServices.RuntimeInformation]::IsOSPlatform(
    [System.Runtime.InteropServices.OSPlatform]::OSX
)
$linux = [System.Runtime.InteropServices.RuntimeInformation]::IsOSPlatform(
    [System.Runtime.InteropServices.OSPlatform]::Linux
)
$architecture = switch ([System.Runtime.InteropServices.RuntimeInformation]::OSArchitecture.ToString()) {
    'X64' { 'x86_64' }
    'Arm64' { 'aarch64' }
    default { throw 'Unsupported CPU architecture. AgentEnv releases support x64 and arm64.' }
}
$platform = if ($windows) { 'pc-windows-msvc' } elseif ($mac) { 'apple-darwin' } elseif ($linux) { 'unknown-linux-gnu' } else { throw 'Unsupported operating system.' }
$extension = if ($windows) { '.exe' } else { '' }
$asset = "agentenv-$architecture-$platform$extension"

if (-not $InstallDir) {
    $InstallDir = if ($windows) {
        Join-Path $env:LOCALAPPDATA 'Programs\agentenv\bin'
    } else {
        Join-Path $HOME '.local/bin'
    }
}
$releaseRoot = if ($env:AGENTENV_RELEASE_BASE_URL) {
    $env:AGENTENV_RELEASE_BASE_URL.TrimEnd('/')
} else {
    'https://github.com/UnifiedAgentEnvironment/agentenv/releases'
}
$releaseUrl = if ($Tag -eq 'latest') { "$releaseRoot/latest/download" } else { "$releaseRoot/download/$Tag" }
$token = if ($env:GH_TOKEN) { $env:GH_TOKEN } else { $env:GITHUB_TOKEN }

$temporary = Join-Path ([System.IO.Path]::GetTempPath()) ("agentenv-install-" + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $temporary | Out-Null
$candidate = Join-Path $temporary $asset
$checksumFile = "$candidate.sha256"
$staged = $null
$ProgressPreference = 'SilentlyContinue'
try {
    if ($PSBoundParameters.ContainsKey('BuildRun')) {
        if ($env:AGENTENV_RELEASE_BASE_URL) { throw '-BuildRun cannot be combined with AGENTENV_RELEASE_BASE_URL.' }
        if (-not $token -and (Get-Command gh -ErrorAction SilentlyContinue)) {
            $tokenOutput = & gh auth token --hostname github.com 2>$null
            if ($LASTEXITCODE -eq 0) { $token = ($tokenOutput | Out-String).Trim() }
        }
        if (-not $token) {
            Write-ReportLine '  !  Build upgrade skipped: GitHub authentication is unavailable.'
            Wait-ReportClose
            return
        }
        $headers = @{ Authorization = "Bearer $token"; Accept = 'application/vnd.github+json' }
        $api = "https://api.github.com/repos/UnifiedAgentEnvironment/agentenv/actions/runs/$BuildRun/artifacts?per_page=100"
        $runArtifacts = Invoke-RestMethod -Uri $api -Headers $headers
        $artifactName = "agentenv-$architecture-$platform"
        $artifact = $runArtifacts.artifacts | Where-Object { $_.name -eq $artifactName -and -not $_.expired } | Select-Object -First 1
        if (-not $artifact) { throw "Build $BuildRun has no unexpired $artifactName artifact." }
        $archive = Join-Path $temporary 'artifact.zip'
        $extractDirectory = Join-Path $temporary 'artifact'
        New-Item -ItemType Directory -Path $extractDirectory | Out-Null
        Invoke-WebRequest -Uri $artifact.archive_download_url -Headers $headers -OutFile $archive -UseBasicParsing
        Add-Type -AssemblyName System.IO.Compression.FileSystem
        [System.IO.Compression.ZipFile]::ExtractToDirectory($archive, $extractDirectory)
        $artifactBinary = Join-Path $extractDirectory $asset
        $artifactChecksum = "$artifactBinary.sha256"
        if (-not (Test-Path -LiteralPath $artifactBinary -PathType Leaf) -or -not (Test-Path -LiteralPath $artifactChecksum -PathType Leaf)) {
            throw "Build artifact does not contain $asset and its checksum."
        }
        Copy-Item -LiteralPath $artifactBinary -Destination $candidate
        Copy-Item -LiteralPath $artifactChecksum -Destination $checksumFile
    } elseif ($token -and -not $env:AGENTENV_RELEASE_BASE_URL) {
        $headers = @{ Authorization = "Bearer $token"; Accept = 'application/vnd.github+json' }
        $api = if ($Tag -eq 'latest') {
            'https://api.github.com/repos/UnifiedAgentEnvironment/agentenv/releases/latest'
        } else {
            "https://api.github.com/repos/UnifiedAgentEnvironment/agentenv/releases/tags/$Tag"
        }
        $release = Invoke-RestMethod -Uri $api -Headers $headers
        $binaryAsset = $release.assets | Where-Object name -eq $asset | Select-Object -First 1
        $checksumAsset = $release.assets | Where-Object name -eq "$asset.sha256" | Select-Object -First 1
        if (-not $binaryAsset -or -not $checksumAsset) {
            throw "Release $Tag does not contain $asset and its checksum."
        }
        $headers.Accept = 'application/octet-stream'
        Invoke-WebRequest -Uri $binaryAsset.url -Headers $headers -OutFile $candidate -UseBasicParsing
        Invoke-WebRequest -Uri $checksumAsset.url -Headers $headers -OutFile $checksumFile -UseBasicParsing
    } else {
        Invoke-WebRequest -Uri "$releaseUrl/$asset" -OutFile $candidate -UseBasicParsing
        Invoke-WebRequest -Uri "$releaseUrl/$asset.sha256" -OutFile $checksumFile -UseBasicParsing
    }

    Write-ReportStep 'Downloaded release and checksum'
    $checksumText = Get-Content -LiteralPath $checksumFile -Raw
    if ($checksumText -notmatch '^\s*([0-9a-fA-F]{64})\b') {
        throw "Release checksum for $asset is invalid."
    }
    $expected = $Matches[1].ToLowerInvariant()
    $actual = (Get-FileHash -LiteralPath $candidate -Algorithm SHA256).Hash.ToLowerInvariant()
    if ($actual -ne $expected) {
        throw "Checksum mismatch for $asset. The installed binary was not changed."
    }
    if (-not $windows) {
        & chmod +x $candidate
        if ($LASTEXITCODE -ne 0) { throw 'Cannot make the downloaded binary executable.' }
    }
    $version = (& $candidate --version | Out-String).Trim()
    if ($LASTEXITCODE -ne 0 -or -not $version) {
        throw 'Downloaded binary did not pass its version check.'
    }
    Write-ReportStep 'Verified checksum and version'

    New-Item -ItemType Directory -Path $InstallDir -Force | Out-Null
    $InstallDir = (Resolve-Path -LiteralPath $InstallDir).Path
    $destination = Join-Path $InstallDir "agentenv$extension"
    $staged = Join-Path $InstallDir ('.agentenv-install-' + [guid]::NewGuid().ToString('N'))
    Copy-Item -LiteralPath $candidate -Destination $staged
    if (-not $windows) {
        & chmod +x $staged
        if ($LASTEXITCODE -ne 0) { throw 'Cannot make the staged binary executable.' }
    }
    if ($ParentPid -gt 0) {
        for ($attempt = 0; $attempt -lt 300 -and (Get-Process -Id $ParentPid -ErrorAction SilentlyContinue); $attempt++) {
            Start-Sleep -Milliseconds 200
        }
        if (Get-Process -Id $ParentPid -ErrorAction SilentlyContinue) {
            throw "AgentEnv process $ParentPid did not exit; cannot replace a running executable."
        }
    }

    if (Test-Path -LiteralPath $destination) {
        $backup = Join-Path $InstallDir ('.agentenv-backup-' + [guid]::NewGuid().ToString('N'))
        Move-Item -LiteralPath $destination -Destination $backup
        try {
            Move-Item -LiteralPath $staged -Destination $destination
        } catch {
            Move-Item -LiteralPath $backup -Destination $destination
            throw
        }
        Remove-Item -LiteralPath $backup -Force
    } else {
        Move-Item -LiteralPath $staged -Destination $destination
    }
    $staged = $null
    Write-ReportStep 'Installed binary'
    $shellNote = ''

    if ($windows) {
        $separator = [System.IO.Path]::PathSeparator
        $userPath = [Environment]::GetEnvironmentVariable('Path', 'User')
        if (-not $userPath) { $userPath = '' }
        if ($InstallDir -notin @($userPath -split [regex]::Escape([string]$separator))) {
            $prefix = $userPath.TrimEnd([char]$separator)
            $nextPath = if ($prefix) { "$prefix$separator$InstallDir" } else { $InstallDir }
            [Environment]::SetEnvironmentVariable('Path', $nextPath, 'User')
        }
        if ($InstallDir -notin @($env:Path -split [regex]::Escape([string]$separator))) {
            $env:Path += "$separator$InstallDir"
        }
    } elseif ($InstallDir -notin @($env:PATH -split [regex]::Escape([string][System.IO.Path]::PathSeparator))) {
        $shellNote = "Add $InstallDir to PATH or open a new terminal"
    }

    if ($operation -eq 'UPGRADE' -and -not $reportQuiet) {
        try {
            & $destination workspace migrate
            if ($LASTEXITCODE -ne 0) {
                Write-Warning 'Workspace migration needs attention. Run agentenv workspace migrate.'
            }
        } catch {
            Write-Warning 'Workspace migration could not be checked. Run agentenv workspace migrate.'
        }
    }
    if (-not $NoShellIntegration) {
        $profilePath = $PROFILE.CurrentUserAllHosts
        if ((Test-Path -LiteralPath $profilePath) -and -not (Test-Path -LiteralPath $profilePath -PathType Leaf)) {
            throw "Shell profile $profilePath is not a regular file."
        }
        $profilesToCheck = @($profilePath, $PROFILE.CurrentUserCurrentHost) | Select-Object -Unique
        $alreadyConfigured = $false
        foreach ($candidateProfile in $profilesToCheck) {
            if ((Test-Path -LiteralPath $candidateProfile -PathType Leaf) -and (Select-String -LiteralPath $candidateProfile -SimpleMatch 'agentenv workspace shell-init powershell' -Quiet)) {
                $alreadyConfigured = $true
                break
            }
        }
        if ($alreadyConfigured) {
            $shellNote = "Already configured in $profilePath"
        } else {
            New-Item -ItemType Directory -Path (Split-Path -Parent $profilePath) -Force | Out-Null
            $quotedDir = $InstallDir.Replace("'", "''")
            $block = @'

# >>> agentenv workspace shell integration >>>
$agentEnvDirectory = '__AGENTENV_DIR__'
if ($agentEnvDirectory -notin @($env:Path -split [regex]::Escape([string][System.IO.Path]::PathSeparator))) {
    $env:Path = $agentEnvDirectory + [System.IO.Path]::PathSeparator + $env:Path
}
Invoke-Expression (agentenv workspace shell-init powershell | Out-String)
# <<< agentenv workspace shell integration <<<
'@
            Add-Content -LiteralPath $profilePath -Value $block.Replace('__AGENTENV_DIR__', $quotedDir) -Encoding UTF8
            $shellNote = "Added to $profilePath; open a new PowerShell session"
        }
    }
    $releaseVersion = $version
    $commit = 'unavailable'
    if ($version -match '^(.*?) - hash: (.+)$') {
        $releaseVersion = $Matches[1]
        $commit = $Matches[2]
    }
    Write-ReportLine ''
    Write-ReportLine "${green}$(Get-ReportRule)${reset}"
    Write-ReportLine ''
    if ($operation -eq 'UPGRADE') {
        Write-ReportLine '  Upgrade complete'
        Write-ReportLine ''
        $previous = if ($env:AGENTENV_PREVIOUS_VERSION) { $env:AGENTENV_PREVIOUS_VERSION } else { 'unknown' }
        Write-ReportLine ("  {0,-11} {1}" -f 'Previous', $previous)
    } else {
        Write-ReportLine '  Installation complete'
        Write-ReportLine ''
        Write-ReportLine ("  {0,-11} {1}" -f 'Platform', "$architecture-$platform")
    }
    Write-ReportLine ("  {0,-11} {1}" -f 'Version', $releaseVersion)
    Write-ReportLine ("  {0,-11} {1}" -f 'Commit', $commit)
    Write-ReportLine ("  {0,-11} {1}" -f 'Binary', $destination)
    if ($shellNote) { Write-ReportLine ("  {0,-11} {1}" -f 'Shell', $shellNote) }
} finally {
    if ($staged -and (Test-Path -LiteralPath $staged)) {
        Remove-Item -LiteralPath $staged -Force
    }
    Remove-Item -LiteralPath $temporary -Recurse -Force -ErrorAction SilentlyContinue
    if ($CleanupSelf -and $PSCommandPath) {
        Remove-Item -LiteralPath $PSCommandPath -Force -ErrorAction SilentlyContinue
    }
}
Wait-ReportClose
Write-ReportLine ''
