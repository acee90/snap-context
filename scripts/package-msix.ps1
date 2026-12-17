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

Add-Type -AssemblyName System.Drawing
$icon = [Drawing.Image]::FromFile("$tauri/icons/128x128.png")
try {
    foreach ($size in 44, 50, 150) {
        $name = if ($size -eq 50) { 'StoreLogo' } else { "Square${size}x${size}Logo" }
        $bitmap = [Drawing.Bitmap]::new($icon, $size, $size)
        try { $bitmap.Save("$assets/$name.png", [Drawing.Imaging.ImageFormat]::Png) }
        finally { $bitmap.Dispose() }
    }
} finally { $icon.Dispose() }

$package = "$out/Captr-$storeVersion-x64.msix"
& $sdk.FullName pack /d $stage /p $package /o
if ($LASTEXITCODE -ne 0) { throw 'MakeAppx failed.' }
Write-Output "Partner Center package: $package"
