# Compile l'application et prépare un dossier autonome : dist\Voix naturelle
$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot
cargo build --release
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
$dist = Join-Path $PSScriptRoot 'dist\Voix naturelle'
New-Item -ItemType Directory -Force "$dist\models" | Out-Null
Copy-Item 'target\release\voix-naturelle.exe' "$dist\Voix naturelle.exe" -Force
foreach ($dll in 'onnxruntime.dll', 'onnxruntime_providers_shared.dll', 'sherpa-onnx-c-api.dll') {
    Copy-Item "target\release\$dll" $dist -Force
}
Copy-Item 'models\supertonic-3' "$dist\models" -Recurse -Force
Copy-Item 'licences' $dist -Recurse -Force
Copy-Item 'vendor\smooth-motion\LICENSE-MIT' "$dist\licences\Smooth.txt" -Force
Copy-Item 'LICENSE' "$dist\licences\Voix-naturelle-MIT.txt" -Force
Copy-Item 'PRIVACY.md','CODE_SIGNING.md' $dist -Force
Write-Host "Prêt : $dist"
