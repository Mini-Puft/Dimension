# Collects the OpenCascade libraries the kernel uses into rust\deps\runtime and makes link files for them in
# rust\deps\link. Downloads nothing: they come from the Python environment, the very ones the Python version runs on.
$ErrorActionPreference = 'Stop'
$rust = Split-Path $PSScriptRoot
$from = Join-Path (Split-Path $rust) '.venv\Lib\site-packages\cadquery_ocp.libs'
$run = Join-Path $rust 'deps\runtime'; $link = Join-Path $rust 'deps\link'
New-Item -ItemType Directory -Force $run, $link | Out-Null
$vs = & "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe" -latest -property installationPath
$tools = Get-ChildItem "$vs\VC\Tools\MSVC" | Sort-Object { [version]$_.Name } | Select-Object -Last 1
$bin = Join-Path $tools.FullName 'bin\Hostx64\x64'
$todo = [System.Collections.Queue]@('TKernel','TKMath','TKG2d','TKG3d','TKGeomBase','TKBRep','TKGeomAlgo','TKTopAlgo','TKPrim','TKBO','TKBool','TKShHealing','TKMesh','TKHLR','TKXSBase','TKDESTEP','TKDEIGES')
$linked = @($todo); $seen = @{}
while ($todo.Count) {
  $name = $todo.Dequeue(); if ($seen[$name]) { continue }; $seen[$name] = $true
  $dll = Get-ChildItem $from -Filter "$name-*.dll" | Select-Object -First 1
  if (-not $dll) { throw "$name not found in $from" }
  Copy-Item $dll.FullName $run -Force
  & "$bin\dumpbin.exe" /nologo /dependents $dll.FullName | ForEach-Object { if ($_ -match '^\s+((\w+)-[0-9a-f]{32}\.dll)') { $todo.Enqueue($Matches[2]) } }
  if ($linked -contains $name) {
    $def = @("LIBRARY `"$($dll.Name)`"", 'EXPORTS')
    $def += & "$bin\dumpbin.exe" /nologo /exports $dll.FullName | ForEach-Object { if ($_ -match '^\s+\d+\s+[0-9A-F]+\s+[0-9A-F]{8}\s+(\S+)') { "  $($Matches[1])" } }
    [IO.File]::WriteAllLines("$link\$name.def", $def)
    & "$bin\lib.exe" /nologo /machine:x64 "/def:$link\$name.def" "/out:$link\$name.lib" | Out-Null
    if ($LASTEXITCODE) { throw "lib.exe failed for $name" }
    Remove-Item "$link\$name.def", "$link\$name.exp"
  }
}
Get-ChildItem $run | Measure-Object Length -Sum | ForEach-Object { "$($_.Count) libraries, $([math]::Round($_.Sum/1MB)) MB" }
