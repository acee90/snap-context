param([string]$Executable = "$PSScriptRoot/../src-tauri/target/release/captr.exe")
$ErrorActionPreference = 'Stop'
$tauri = (Resolve-Path "$PSScriptRoot/../src-tauri").Path
$exe = (Resolve-Path -LiteralPath $Executable).Path
$sdk = Get-ChildItem "${env:ProgramFiles(x86)}/Windows Kits/10/bin/*/x64/makeappx.exe" |
    Sort-Object { [version]$_.Directory.Parent.Name } -Descending | Select-Object -First 1
if (!$sdk) { throw 'Install the Windows SDK with MakeAppx.exe.' }

# Store versions cannot begin with zero. Keep the offset for all future releases.
$version = [version](Get-Content "$tauri/tauri.conf.json" -Raw | ConvertFrom-Json).version
$storeVersion = "$($version.Major + 1).$($version.Minor).$($version.Build).0"
$out = [IO.Directory]::CreateDirectory("$tauri/target/store").FullName
$stage = [IO.Directory]::CreateDirectory("$tauri/target/msix-work/$([guid]::NewGuid())").FullName
$assets = [IO.Directory]::CreateDirectory("$stage/Assets").FullName
Copy-Item -LiteralPath $exe -Destination "$stage/captr.exe"
[xml]$manifest = Get-Content "$tauri/msix/AppxManifest.xml" -Raw -Encoding UTF8
$manifest.Package.Identity.Version = $storeVersion
$manifest.Save("$stage/AppxManifest.xml")

Copy-Item "$tauri/msix/Assets/*.png" $assets
# Without the unplated names, Windows shrinks the taskbar icon onto a plate.
foreach ($icon in Get-ChildItem "$assets/Square44x44Logo.targetsize-*.png") {
    foreach ($form in 'unplated', 'lightunplated') {
        Copy-Item -LiteralPath $icon.FullName "$assets/$($icon.BaseName)_altform-$form.png"
    }
}

# Windows finds the sized icons through an index. Keep it in one file instead of resource packages.
$makepri = Join-Path $sdk.DirectoryName 'makepri.exe'
$config = "$tauri/target/msix-work/priconfig.xml"
& $makepri createconfig /cf $config /dq ko-KR /pv 10.0.0 /o
if ($LASTEXITCODE -ne 0) { throw 'MakePri could not write its configuration.' }
[xml]$pri = Get-Content $config -Raw
$packaging = $pri.SelectSingleNode('/resources/packaging')
if ($packaging) { [void]$packaging.ParentNode.RemoveChild($packaging) }
$pri.Save($config)
& $makepri new /pr $stage /cf $config /mn "$stage/AppxManifest.xml" /of "$stage/resources.pri" /o
if ($LASTEXITCODE -ne 0) { throw 'MakePri failed.' }

$package = "$out/Captr-$storeVersion-x64.msix"
& $sdk.FullName pack /d $stage /p $package /o
if ($LASTEXITCODE -ne 0) { throw 'MakeAppx failed.' }
Write-Output "Partner Center package: $package"
