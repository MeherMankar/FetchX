[CmdletBinding()]
param(
    [string]$Serial,
    [int]$Port = 0,
    [int]$TimeoutSeconds = 120
)

$ErrorActionPreference = "Stop"
$repositoryRoot = (Resolve-Path (Join-Path $PSScriptRoot "..\..")).Path
$androidRoot = Join-Path $repositoryRoot "apps\android"
$gradle = Join-Path $androidRoot "gradlew.bat"
$gradleUserHome = Join-Path $repositoryRoot "target\android-recovery-gradle-home"
$appPackage = "dev.fetchx.app.phase30test"
$testPackage = "$appPackage.test"
$testRunner = "$testPackage/androidx.test.runner.AndroidJUnitRunner"
$testClass = "dev.fetchx.app.Phase30DownloadRecoveryInstrumentedTest"
$markerName = "phase30-http-recovery.json"
$outputName = "phase30-http-recovery.bin"
$adbCommand = Get-Command adb.exe -ErrorAction SilentlyContinue
if ($null -eq $adbCommand) {
    throw "adb.exe is not on PATH. Install Android platform-tools or add adb.exe to PATH."
}
$adbPath = $adbCommand.Source
$tempRoot = Join-Path $repositoryRoot ("target\phase30-recovery-" + [guid]::NewGuid().ToString("N"))
$serverJob = $null
$reverseAdded = $false
$appInstalled = $false
$runSucceeded = $false
$nativeBuildEnvironment = @{}
$nativeBuildEnvironmentCaptured = $false
$nativeBuildEnvironmentNames = @(
    "ANDROID_NDK_HOME",
    "ANDROID_NDK_ROOT",
    "BINDGEN_EXTRA_CLANG_ARGS",
    "JAVA_TOOL_OPTIONS",
    "CLANG_PATH",
    "CC_aarch64_linux_android",
    "CXX_aarch64_linux_android",
    "AR_aarch64_linux_android",
    "CC_x86_64_linux_android",
    "CXX_x86_64_linux_android",
    "AR_x86_64_linux_android"
)
$releasePath = Join-Path $tempRoot "release-server"
$jobErrorPath = Join-Path $tempRoot "server-error.txt"
$requestLogPath = Join-Path $tempRoot "requests.log"
$readyPath = Join-Path $tempRoot "server-ready"
$bodyPath = Join-Path $tempRoot $outputName
$expectedOffsetPath = Join-Path $tempRoot "expected-offset"

function Invoke-Adb {
    param(
        [string[]]$Arguments,
        [switch]$AllowFailure
    )

    $adbArguments = @()
    if (-not [string]::IsNullOrWhiteSpace($Serial)) {
        $adbArguments += @("-s", $Serial)
    }
    $adbArguments += $Arguments
    $previousErrorActionPreference = $ErrorActionPreference
    $ErrorActionPreference = "Continue"
    try {
        $output = & $adbPath @adbArguments 2>&1
        $exitCode = $LASTEXITCODE
    } finally {
        $ErrorActionPreference = $previousErrorActionPreference
    }
    if ($exitCode -ne 0 -and -not $AllowFailure) {
        throw "adb $($Arguments -join ' ') failed ($exitCode): $($output -join "`n")"
    }
    return ($output -join "`n")
}

function ConvertTo-ProcessArgument {
    param([string]$Value)
    if ($Value.Contains('"')) {
        return '"' + $Value.Replace('"', '\"') + '"'
    }
    if ($Value -match '\s') {
        return '"' + $Value + '"'
    }
    return $Value
}

function Start-Instrumentation {
    param(
        [string]$Phase,
        [string]$OutputPath,
        [string]$ErrorPath
    )

    $arguments = @()
    if (-not [string]::IsNullOrWhiteSpace($Serial)) {
        $arguments += @("-s", $Serial)
    }
    $arguments += @(
        "shell", "am", "instrument", "-w",
        "-e", "class", $testClass,
        "-e", "phase", $Phase
    )
    if ($Phase -eq "prepare") {
        $arguments += @("-e", "fixtureUrl", "http://127.0.0.1:$Port/$outputName")
    }
    $arguments += $testRunner
    $argumentLine = ($arguments | ForEach-Object { ConvertTo-ProcessArgument $_ }) -join " "
    $startInfo = [System.Diagnostics.ProcessStartInfo]::new()
    $startInfo.FileName = $adbPath
    $startInfo.Arguments = $argumentLine
    $startInfo.UseShellExecute = $false
    $startInfo.CreateNoWindow = $true
    $startInfo.RedirectStandardOutput = $true
    $startInfo.RedirectStandardError = $true
    $process = [System.Diagnostics.Process]::new()
    $process.StartInfo = $startInfo
    if (-not $process.Start()) {
        throw "Could not start adb instrumentation phase '$Phase'."
    }
    $process | Add-Member -NotePropertyName OutputPath -NotePropertyValue $OutputPath
    $process | Add-Member -NotePropertyName ErrorPath -NotePropertyValue $ErrorPath
    $process | Add-Member -NotePropertyName OutputTask -NotePropertyValue $process.StandardOutput.ReadToEndAsync()
    $process | Add-Member -NotePropertyName ErrorTask -NotePropertyValue $process.StandardError.ReadToEndAsync()
    return $process
}

function Complete-Instrumentation {
    param([System.Diagnostics.Process]$Instrumentation)

    $Instrumentation.WaitForExit()
    [System.IO.File]::WriteAllText(
        $Instrumentation.OutputPath,
        $Instrumentation.OutputTask.GetAwaiter().GetResult()
    )
    [System.IO.File]::WriteAllText(
        $Instrumentation.ErrorPath,
        $Instrumentation.ErrorTask.GetAwaiter().GetResult()
    )
    return $Instrumentation.ExitCode
}

function Wait-ForMarker {
    param([System.Diagnostics.Process]$Instrumentation)

    $deadline = [DateTime]::UtcNow.AddSeconds($TimeoutSeconds)
    while ([DateTime]::UtcNow -lt $deadline) {
        $text = Invoke-Adb @("shell", "run-as", $appPackage, "cat", "files/$markerName") -AllowFailure
        try {
            $marker = $text | ConvertFrom-Json -ErrorAction Stop
            if ($marker.downloadId -and $marker.partialBytes -gt 0) {
                return $marker
            }
        } catch {
            # The prepare phase writes the marker only after partial bytes are persisted.
        }
        $Instrumentation.Refresh()
        if ($Instrumentation.HasExited) {
            Complete-Instrumentation $Instrumentation | Out-Null
            $stdoutPath = Join-Path $tempRoot "prepare.stdout"
            $stderrPath = Join-Path $tempRoot "prepare.stderr"
            $stdout = if (Test-Path $stdoutPath) {
                Get-Content $stdoutPath -Raw
            } else {
                ""
            }
            $stderr = if (Test-Path $stderrPath) {
                Get-Content $stderrPath -Raw
            } else {
                ""
            }
            throw "Prepare instrumentation exited before persisting its marker.`n$stdout`n$stderr"
        }
        if ($serverJob.State -eq "Failed") {
            throw "HTTP fixture failed: $(Get-Content $jobErrorPath -Raw -ErrorAction SilentlyContinue)"
        }
        Start-Sleep -Milliseconds 250
    }
    throw "Timed out waiting for the Android partial-download marker."
}

try {
    New-Item -Path $tempRoot -ItemType Directory | Out-Null

    $deviceState = Invoke-Adb @("get-state")
    if ($deviceState.Trim() -ne "device") {
        throw "Selected Android target is not in the 'device' state: $deviceState"
    }

    $deviceAbi = (Invoke-Adb @("shell", "getprop", "ro.product.cpu.abi")).Trim()
    if ($deviceAbi -notin @("arm64-v8a", "x86_64")) {
        throw "The recovery harness supports arm64-v8a and x86_64 Android targets; found '$deviceAbi'."
    }

    if ($Port -eq 0) {
        $probe = [System.Net.Sockets.TcpListener]::new([System.Net.IPAddress]::Loopback, 0)
        $probe.Start()
        $Port = ([System.Net.IPEndPoint]$probe.LocalEndpoint).Port
        $probe.Stop()
    }
    if ($Port -lt 1 -or $Port -gt 65535) {
        throw "Port must be between 1 and 65535."
    }

    $payload = New-Object byte[] (3 * 1024 * 1024)
    for ($index = 0; $index -lt $payload.Length; $index++) {
        $payload[$index] = [byte]($index % 251)
    }
    [System.IO.File]::WriteAllBytes($bodyPath, $payload)
    $expectedHash = (Get-FileHash -Path $bodyPath -Algorithm SHA256).Hash.ToLowerInvariant()
    $initialChunkBytes = 1MB

    $nativeJniLibs = Join-Path $tempRoot "phase30Test-jniLibs"
    New-Item -Path $nativeJniLibs -ItemType Directory | Out-Null
    foreach ($name in $nativeBuildEnvironmentNames) {
        $nativeBuildEnvironment[$name] = [Environment]::GetEnvironmentVariable($name, "Process")
    }
    $nativeBuildEnvironmentCaptured = $true
    $ndkRoot = if ($env:ANDROID_NDK_HOME) {
        $env:ANDROID_NDK_HOME
    } elseif ($env:ANDROID_NDK_ROOT) {
        $env:ANDROID_NDK_ROOT
    } else {
        $sdkRoot = if ($env:ANDROID_SDK_ROOT) { $env:ANDROID_SDK_ROOT } else { $env:ANDROID_HOME }
        if ([string]::IsNullOrWhiteSpace($sdkRoot)) {
            throw "Set ANDROID_NDK_HOME or ANDROID_SDK_ROOT before running the Android recovery harness."
        }
        Join-Path $sdkRoot "ndk\27.2.12479018"
    }
    if (-not (Test-Path $ndkRoot)) {
        throw "Android NDK not found at $ndkRoot."
    }
    $env:ANDROID_NDK_HOME = $ndkRoot
    $env:ANDROID_NDK_ROOT = $ndkRoot
    $clangResourceRoot = Join-Path $ndkRoot "toolchains\llvm\prebuilt\windows-x86_64\lib\clang"
    $clangResource = Get-ChildItem -LiteralPath $clangResourceRoot -Directory |
        Where-Object { $_.Name -match '^\d+(\.\d+)*$' } |
        Sort-Object {
            $versionParts = @($_.Name.Split("."))
            while ($versionParts.Count -lt 2) {
                $versionParts += "0"
            }
            [version]($versionParts -join ".")
        } -Descending |
        Select-Object -First 1
    if ($null -eq $clangResource) {
        throw "Could not locate NDK clang resource headers under $clangResourceRoot."
    }
    $clangInclude = Join-Path $clangResource.FullName "include"
    if (-not (Test-Path (Join-Path $clangInclude "stdbool.h"))) {
        throw "NDK standard C headers are missing under $clangInclude."
    }
    $ndkBin = Join-Path $ndkRoot "toolchains\llvm\prebuilt\windows-x86_64\bin"
    $env:CLANG_PATH = Join-Path $ndkBin "clang.exe"
    $env:BINDGEN_EXTRA_CLANG_ARGS = "-I$clangInclude"
    if ($deviceAbi -eq "arm64-v8a") {
        $targetTriple = "aarch64-linux-android"
        $ccVariable = "CC_aarch64_linux_android"
        $cxxVariable = "CXX_aarch64_linux_android"
        $arVariable = "AR_aarch64_linux_android"
        $compilerPrefix = "aarch64-linux-android33"
    } else {
        $targetTriple = "x86_64-linux-android"
        $ccVariable = "CC_x86_64_linux_android"
        $cxxVariable = "CXX_x86_64_linux_android"
        $arVariable = "AR_x86_64_linux_android"
        $compilerPrefix = "x86_64-linux-android33"
    }
    [Environment]::SetEnvironmentVariable(
        $ccVariable,
        (Join-Path $ndkBin "$compilerPrefix-clang.cmd"),
        "Process"
    )
    [Environment]::SetEnvironmentVariable(
        $cxxVariable,
        (Join-Path $ndkBin "$compilerPrefix-clang++.cmd"),
        "Process"
    )
    [Environment]::SetEnvironmentVariable(
        $arVariable,
        (Join-Path $ndkBin "llvm-ar.exe"),
        "Process"
    )
    & cargo build --target $targetTriple -p fetchx-android-bridge `
        --features phase30-android-test-local-http
    if ($LASTEXITCODE -ne 0) {
        throw "Test-only Android bridge build failed; inspect the Cargo output above."
    }
    $compiledLibrary = Join-Path $repositoryRoot "target\$targetTriple\debug\libfetchx_android_bridge.so"
    if (-not (Test-Path $compiledLibrary)) {
        throw "Test-only Android bridge build did not produce $compiledLibrary."
    }
    $abiDirectory = Join-Path $nativeJniLibs $deviceAbi
    New-Item -Path $abiDirectory -ItemType Directory | Out-Null
    Copy-Item -LiteralPath $compiledLibrary -Destination (Join-Path $abiDirectory "libfetchx_android_bridge.so")
    $libcxx = Join-Path $ndkRoot "toolchains\llvm\prebuilt\windows-x86_64\sysroot\usr\lib\$targetTriple\libc++_shared.so"
    if (-not (Test-Path $libcxx)) {
        $libcxx = Join-Path $ndkRoot "sources\cxx-stl\llvm-libc++\libs\$deviceAbi\libc++_shared.so"
    }
    if (-not (Test-Path $libcxx)) {
        throw "Could not find libc++_shared.so for $deviceAbi in the Android NDK."
    }
    Copy-Item -LiteralPath $libcxx -Destination (Join-Path $abiDirectory "libc++_shared.so")

    Push-Location $androidRoot
    try {
        $sharedGradleHome = if ($env:GRADLE_USER_HOME) {
            $env:GRADLE_USER_HOME
        } else {
            Join-Path $env:USERPROFILE ".gradle"
        }
        New-Item -Path (Join-Path $gradleUserHome "caches") -ItemType Directory -Force | Out-Null
        New-Item -Path (Join-Path $gradleUserHome "wrapper") -ItemType Directory -Force | Out-Null
        $sharedModuleCache = Join-Path $sharedGradleHome "caches\modules-2"
        $moduleCache = Join-Path $gradleUserHome "caches\modules-2"
        if (Test-Path $moduleCache) {
            $moduleCacheItem = Get-Item -LiteralPath $moduleCache -Force
            if (($moduleCacheItem.Attributes -band [System.IO.FileAttributes]::ReparsePoint) -ne 0) {
                $linkTarget = [System.IO.Path]::GetFullPath([string]$moduleCacheItem.Target)
                $expectedTarget = [System.IO.Path]::GetFullPath($sharedModuleCache)
                if ($linkTarget -ine $expectedTarget) {
                    throw "Refusing to replace unexpected Gradle module-cache link '$moduleCache' -> '$linkTarget'."
                }
                [System.IO.Directory]::Delete($moduleCache, $false)
            }
        }
        if (-not (Test-Path $moduleCache)) {
            New-Item -Path $moduleCache -ItemType Directory | Out-Null
        }
        foreach ($cache in @(
            @{
                Link = Join-Path $gradleUserHome "wrapper\dists"
                Target = Join-Path $sharedGradleHome "wrapper\dists"
            }
        )) {
            if (-not (Test-Path $cache.Link) -and (Test-Path $cache.Target)) {
                New-Item -Path $cache.Link -ItemType Junction -Target $cache.Target | Out-Null
            }
        }
        $env:JAVA_TOOL_OPTIONS = "$($env:JAVA_TOOL_OPTIONS) -Djava.net.preferIPv4Stack=true -Djava.net.preferIPv6Addresses=false".Trim()
        & $gradle --gradle-user-home $gradleUserHome `
            :app:assemblePhase30Test :app:assemblePhase30TestAndroidTest `
            "-Pphase30TestJniLibs=$nativeJniLibs"
        if ($LASTEXITCODE -ne 0) {
            throw "Android phase30Test APK assembly failed with exit code $LASTEXITCODE."
        }
    } finally {
        Pop-Location
    }

    $appApk = Join-Path $androidRoot "app\build\outputs\apk\phase30Test\app-phase30Test.apk"
    $testApk = Join-Path $androidRoot "app\build\outputs\apk\androidTest\phase30Test\app-phase30Test-androidTest.apk"
    if (-not (Test-Path $appApk) -or -not (Test-Path $testApk)) {
        throw "Could not find the phase30Test app and instrumentation APKs after assembly."
    }

    Invoke-Adb @("install", "-r", "-t", $appApk) | Out-Null
    $appInstalled = $true
    Invoke-Adb @("install", "-r", "-t", $testApk) | Out-Null
    Invoke-Adb @("shell", "pm", "clear", $appPackage) | Out-Null
    Invoke-Adb @("reverse", "tcp:$Port", "tcp:$Port") | Out-Null
    $reverseAdded = $true

    $serverJob = Start-Job -ArgumentList @(
        $Port, $bodyPath, $initialChunkBytes, $readyPath, $releasePath,
        $expectedOffsetPath, $requestLogPath, $jobErrorPath
    ) -ScriptBlock {
        param(
            [int]$ListenPort,
            [string]$PayloadPath,
            [int]$FirstChunkLength,
            [string]$ReadyFile,
            [string]$ReleaseFile,
            [string]$ExpectedOffsetFile,
            [string]$RequestLog,
            [string]$ErrorFile
        )

        $ErrorActionPreference = "Stop"
        $listener = $null
        try {
            $body = [System.IO.File]::ReadAllBytes($PayloadPath)
            [System.IO.File]::WriteAllText($RequestLog, "", [System.Text.Encoding]::ASCII)
            $listener = [System.Net.Sockets.TcpListener]::new([System.Net.IPAddress]::Loopback, $ListenPort)
            $listener.Start()
            [System.IO.File]::WriteAllText($ReadyFile, "ready")

            function Read-FixtureRequest {
                param([System.Net.Sockets.TcpListener]$TcpListener)
                $client = $TcpListener.AcceptTcpClient()
                $stream = $client.GetStream()
                $reader = [System.IO.StreamReader]::new(
                    $stream, [System.Text.Encoding]::ASCII, $false, 1024, $true
                )
                $requestLine = $reader.ReadLine()
                $range = ""
                while ($null -ne ($line = $reader.ReadLine()) -and $line.Length -gt 0) {
                    if ($line.StartsWith("Range:", [System.StringComparison]::OrdinalIgnoreCase)) {
                        $range = $line.Substring(6).Trim()
                    }
                }
                return @{
                    Client = $client
                    Stream = $stream
                    Method = ($requestLine -split " ")[0]
                    Range = $range
                }
            }

            function Record-FixtureRequest {
                param($Request)
                $range = if ($Request.Range) { $Request.Range } else { "none" }
                [System.IO.File]::AppendAllText(
                    $RequestLog,
                    "$($Request.Method)|$range`n",
                    [System.Text.Encoding]::ASCII
                )
            }

            function Send-FixtureHeaders {
                param($Request, [string]$Status, [string[]]$Headers)
                $response = "HTTP/1.1 $Status`r`n" + ($Headers -join "`r`n") + "`r`n`r`n"
                $bytes = [System.Text.Encoding]::ASCII.GetBytes($response)
                $Request.Stream.Write($bytes, 0, $bytes.Length)
                $Request.Stream.Flush()
            }

            function Send-FixtureBody {
                param($Request, [byte[]]$Bytes, [int]$Offset, [int]$Count)
                if ($Count -gt 0) {
                    $Request.Stream.Write($Bytes, $Offset, $Count)
                    $Request.Stream.Flush()
                }
            }

            function Reply-Head {
                param($Request, [byte[]]$Bytes)
                Record-FixtureRequest $Request
                if ($Request.Method -ne "HEAD") {
                    throw "Expected HEAD request, got $($Request.Method)"
                }
                Send-FixtureHeaders $Request "200 OK" @(
                    "Content-Length: $($Bytes.Length)",
                    "Accept-Ranges: bytes",
                    'ETag: "fetchx-phase30-fixture"',
                    "Connection: close"
                )
                $Request.Client.Close()
            }

            $head = Read-FixtureRequest $listener
            Reply-Head $head $body

            $initial = Read-FixtureRequest $listener
            Record-FixtureRequest $initial
            if ($initial.Method -ne "GET" -or $initial.Range) {
                throw "Expected an initial full GET, got $($initial.Method) range '$($initial.Range)'"
            }
            Send-FixtureHeaders $initial "200 OK" @(
                "Content-Length: $($body.Length)",
                "Accept-Ranges: bytes",
                'ETag: "fetchx-phase30-fixture"',
                "Connection: keep-alive"
            )
            Send-FixtureBody $initial $body 0 $FirstChunkLength

            $deadline = [DateTime]::UtcNow.AddSeconds(90)
            while (-not (Test-Path $ReleaseFile) -and [DateTime]::UtcNow -lt $deadline) {
                Start-Sleep -Milliseconds 100
            }
            if (-not (Test-Path $ReleaseFile)) {
                throw "Timed out waiting for host process to stop the initial app process."
            }
            $initial.Client.Close()

            $headAfterRestart = Read-FixtureRequest $listener
            Reply-Head $headAfterRestart $body
            $resumed = Read-FixtureRequest $listener
            Record-FixtureRequest $resumed
            if ($resumed.Method -ne "GET" -or $resumed.Range -notmatch "^bytes=(\d+)-$") {
                throw "Expected a ranged resume GET, got $($resumed.Method) range '$($resumed.Range)'"
            }
            $offset = [int]$Matches[1]
            $expectedOffset = [int][System.IO.File]::ReadAllText($ExpectedOffsetFile).Trim()
            if ($offset -ne $expectedOffset -or $offset -ge $body.Length) {
                throw "Resume Range offset $offset did not match persisted partial size $expectedOffset."
            }
            Send-FixtureHeaders $resumed "206 Partial Content" @(
                "Content-Length: $($body.Length - $offset)",
                "Content-Range: bytes $offset-$($body.Length - 1)/$($body.Length)",
                "Accept-Ranges: bytes",
                'ETag: "fetchx-phase30-fixture"',
                "Connection: close"
            )
            Send-FixtureBody $resumed $body $offset ($body.Length - $offset)
            $resumed.Client.Close()
        } catch {
            [System.IO.File]::WriteAllText($ErrorFile, $_.ToString())
            throw
        } finally {
            if ($null -ne $listener) {
                $listener.Stop()
            }
        }
    }

    $readyDeadline = [DateTime]::UtcNow.AddSeconds(15)
    while (-not (Test-Path $readyPath) -and [DateTime]::UtcNow -lt $readyDeadline) {
        if ($serverJob.State -eq "Failed") {
            throw "Could not start local HTTP fixture: $(Get-Content $jobErrorPath -Raw -ErrorAction SilentlyContinue)"
        }
        Start-Sleep -Milliseconds 100
    }
    if (-not (Test-Path $readyPath)) {
        throw "Local HTTP fixture did not become ready."
    }

    Invoke-Adb @("shell", "am", "start", "-n", "$appPackage/dev.fetchx.app.MainActivity") | Out-Null
    $prepareOutput = Join-Path $tempRoot "prepare.stdout"
    $prepareError = Join-Path $tempRoot "prepare.stderr"
    $prepare = Start-Instrumentation "prepare" $prepareOutput $prepareError
    $marker = Wait-ForMarker $prepare
    if ($marker.expectedBytes -ne $payload.Length -or $marker.expectedSha256 -ne $expectedHash) {
        throw "Android prepare marker did not match the fixture payload."
    }
    if ($marker.partialBytes -ne $marker.persistedBytes) {
        Write-Warning "Persisted progress ($($marker.persistedBytes)) differs from .part length ($($marker.partialBytes)); the fixture still validates the actual Range offset."
    }
    [System.IO.File]::WriteAllText($expectedOffsetPath, [string]$marker.partialBytes)

    Invoke-Adb @("shell", "am", "force-stop", $appPackage) | Out-Null
    [System.IO.File]::WriteAllText($releasePath, "resume")
    Invoke-Adb @("shell", "am", "start", "-n", "$appPackage/dev.fetchx.app.MainActivity") | Out-Null
    $prepare.Refresh()
    if (-not $prepare.HasExited) {
        Wait-Process -Id $prepare.Id -Timeout 15 -ErrorAction SilentlyContinue
        $prepare.Refresh()
    }
    if (-not $prepare.HasExited) {
        Stop-Process -Id $prepare.Id -Force
    }

    $serverJob | Wait-Job -Timeout $TimeoutSeconds | Out-Null
    if ($serverJob.State -ne "Completed") {
        throw "HTTP fixture did not receive and complete the resumed Range request: $(Get-Content $jobErrorPath -Raw -ErrorAction SilentlyContinue)"
    }
    $requests = Get-Content $requestLogPath
    $expectedRange = "GET|bytes=$($marker.partialBytes)-"
    if (-not ($requests -contains $expectedRange)) {
        throw "Fixture did not observe the expected resume request '$expectedRange'. Requests: $($requests -join ', ')"
    }

    $verifyOutput = Join-Path $tempRoot "verify.stdout"
    $verifyError = Join-Path $tempRoot "verify.stderr"
    $verify = Start-Instrumentation "verify" $verifyOutput $verifyError
    if (-not $verify.WaitForExit($TimeoutSeconds * 1000)) {
        Stop-Process -Id $verify.Id -Force
        throw "Verify instrumentation exceeded $TimeoutSeconds seconds."
    }
    $verifyExitCode = Complete-Instrumentation $verify
    if ($verifyExitCode -ne 0) {
        $stdout = if (Test-Path $verifyOutput) { Get-Content $verifyOutput -Raw } else { "" }
        $stderr = if (Test-Path $verifyError) { Get-Content $verifyError -Raw } else { "" }
        throw "Verify instrumentation failed ($verifyExitCode).`n$stdout`n$stderr"
    }

    Write-Host "PASS: Android process restart resumed at byte $($marker.partialBytes), completed $($payload.Length) bytes, and verified SHA-256 $expectedHash."
    $runSucceeded = $true
} finally {
    if ($null -ne $serverJob) {
        if (-not (Test-Path $releasePath)) {
            [System.IO.File]::WriteAllText($releasePath, "cleanup")
        }
        if ($serverJob.State -eq "Running") {
            $serverJob | Stop-Job
        }
        $serverJob | Remove-Job -Force -ErrorAction SilentlyContinue
    }
    if ($appInstalled) {
        Invoke-Adb @("shell", "am", "force-stop", $appPackage) -AllowFailure | Out-Null
    }
    if ($reverseAdded) {
        Invoke-Adb @("reverse", "--remove", "tcp:$Port") -AllowFailure | Out-Null
    }
    if ($nativeBuildEnvironmentCaptured) {
        foreach ($name in $nativeBuildEnvironmentNames) {
            [Environment]::SetEnvironmentVariable($name, $nativeBuildEnvironment[$name], "Process")
        }
    }
    if ($runSucceeded -and (Test-Path $tempRoot)) {
        Remove-Item -LiteralPath $tempRoot -Recurse -Force
    } elseif (Test-Path $tempRoot) {
        Write-Warning "Recovery run did not complete; diagnostics preserved at $tempRoot."
    }
}
