# Install Enedi as a person would, install it again over itself, play it, and remove it.
# The saves of that person must outlive all of it.
$ErrorActionPreference = 'Stop'
$setup = Resolve-Path dist/Enedi-Windows-Setup.exe
$app = Join-Path $env:LOCALAPPDATA 'Programs\Enedi'
$saves = Join-Path $env:APPDATA 'DungeonMaster'
$menu = Join-Path $env:APPDATA 'Microsoft\Windows\Start Menu\Programs\Enedi.lnk'

function Run($program, $what) {
  $done = Start-Process $program -ArgumentList '/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART' -Wait -PassThru
  if ($done.ExitCode -ne 0) { throw "$what ended with code $($done.ExitCode)" }
}

New-Item -ItemType Directory -Force $saves | Out-Null
Set-Content (Join-Path $saves 'kept.txt') 'a save'
Run $setup 'Installing'
if (-not (Test-Path $menu)) { throw 'Enedi is not in the Start menu' }

# An update takes away what it no longer ships.
Set-Content (Join-Path $app 'engine\scenarios\retired.yaml') 'id: retired'
Run $setup 'Installing over an older copy'
if (Test-Path (Join-Path $app 'engine\scenarios\retired.yaml')) { throw 'The update left a retired file' }

cargo run --locked --manifest-path core/Cargo.toml --example installed_app -- $app --report dist/installed-setup.json
if ($LASTEXITCODE -ne 0) { throw 'The installed app did not play' }

Run (Join-Path $app 'unins000.exe') 'Removing'
# The uninstaller finishes from a copy of itself.
foreach ($second in 1..30) { if (-not (Test-Path $app)) { break }; Start-Sleep 1 }
if (Test-Path $app) { throw "Removing Enedi left files: $(Get-ChildItem -Recurse -Name $app)" }
if (Test-Path $menu) { throw 'Enedi is still in the Start menu' }
if ((Get-Content (Join-Path $saves 'kept.txt')) -ne 'a save') { throw 'Removing Enedi touched the saves' }
'Enedi was installed, updated, played and removed, and the saves were kept'
