$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot
$h = 'C:\HaxeToolkit\haxe'
$env:HAXEPATH = $h; $env:HAXE_STD_PATH = "$h\std"; $env:PATH = "$h;C:\HaxeToolkit\neko;$env:PATH"
$m = 'addGlobalMetadata("flash.Boot", "@:build(MenuBuild.rootFields())", false)'
& "$h\haxe.exe" -cp . -main Menu -swf menu.swf -swf-version 10 -D swf-header=1920:1080:30:000000 -D no-swf-compress -D swf-script-timeout=5 --macro $m
if ($LASTEXITCODE -ne 0) { throw 'haxe failed' }
python -I swf2gfx.py menu.swf menu.gfx
New-Item -ItemType Directory -Force preview | Out-Null
foreach ($v in 'main', 'spawn') {
    & "$h\haxe.exe" -cp . -main Menu -swf "preview\menu-$v.swf" -swf-version 10 -D swf-header=1920:1080:30:3D5A6B -D no-swf-compress -D "palmetto_preview_$v" --macro $m
}
Write-Host "menu.gfx: $((Get-Item menu.gfx).Length) bytes"
