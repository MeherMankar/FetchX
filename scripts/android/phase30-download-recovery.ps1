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
$tempRoot = Join-Path ([System.IO.Path]::GetTempPath()) ("fetchx-phase30-" + [guid]::NewGuid().ToString("N"))
$serverJob = $null
$reverseAdded = $false
$appInstalled = $false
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
    $output = & $adbPath @adbArguments 2>&1
    $exitCode = $LASTEXITCODE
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
    return Start-Process -FilePath $adbPath `
        -ArgumentList $argumentLine `
        -RedirectStandardOutput $OutputPath `
        -RedirectStandardError $ErrorPath `
        -PassThru `
        -WindowStyle Hidden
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
    & cargo ndk -t $deviceAbi -o $nativeJniLibs build `
        -p fetchx-android-bridge `
        --features phase30-android-test-local-http
    if ($LASTEXITCODE -ne 0) {
        throw "Test-only Android bridge build failed; inspect the cargo-ndk output above."
    }
    $nativeLibrary = Join-Path (Join-Path $nativeJniLibs $deviceAbi) "libfetchx_android_bridge.so"
    if (-not (Test-Path $nativeLibrary)) {
        throw "Test-only Android bridge build did not produce $nativeLibrary."
    }

    Push-Location $androidRoot
    try {
        & $gradle :app:assemblePhase30Test :app:assemblePhase30TestAndroidTest "-Pphase30TestJniLibs=$nativeJniLibs"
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
    if ($verify.ExitCode -ne 0) {
        $stdout = if (Test-Path $verifyOutput) { Get-Content $verifyOutput -Raw } else { "" }
        $stderr = if (Test-Path $verifyError) { Get-Content $verifyError -Raw } else { "" }
        throw "Verify instrumentation failed ($($verify.ExitCode)).`n$stdout`n$stderr"
    }

    Write-Host "PASS: Android process restart resumed at byte $($marker.partialBytes), completed $($payload.Length) bytes, and verified SHA-256 $expectedHash."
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
    if (Test-Path $tempRoot) {
        Remove-Item -LiteralPath $tempRoot -Recurse -Force
    }
}
