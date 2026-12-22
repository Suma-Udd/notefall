# NoteFall installer for Windows.
#
#   powershell -ExecutionPolicy ByPass -c "irm https://raw.githubusercontent.com/Suma-Udd/notefall/main/scripts/install.ps1 | iex"
#
# Downloads the newest Setup.exe from the releases page and runs it. No admin
# rights needed. Run it again to update.

$ErrorActionPreference = "Stop"
$ProgressPreference = "SilentlyContinue"   # the progress bar makes downloads many times slower

function Say($msg) { Write-Host "==> $msg" -ForegroundColor Green }

Say "Looking for the newest NoteFall"
$Release = Invoke-RestMethod "https://api.github.com/repos/Suma-Udd/notefall/releases/latest"
$Asset = $Release.assets | Where-Object name -like "*-Setup.exe" | Select-Object -First 1
if (-not $Asset) { throw "couldn't find the installer in $($Release.tag_name)" }

Say "Downloading $($Asset.name)"
$Setup = Join-Path $env:TEMP $Asset.name
Invoke-WebRequest $Asset.browser_download_url -OutFile $Setup

Say "Installing, NoteFall opens when it's done"
$Run = Start-Process $Setup -ArgumentList "/SILENT", "/SP-", "/SUPPRESSMSGBOXES", "/NORESTART", "/CLOSEAPPLICATIONS" -PassThru
$null = $Run.Handle   # or the exit code gets lost
$Run.WaitForExit()    # not -Wait, that would also wait until you close NoteFall
Remove-Item $Setup -ErrorAction SilentlyContinue
if ($Run.ExitCode -ne 0) { throw "the installer stopped with code $($Run.ExitCode)" }

Say "Done!"
