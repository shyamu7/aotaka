# Run from tgm/ after installing launcher-requirements.txt in the active environment.
$ErrorActionPreference = 'Stop'
Set-Location -LiteralPath $PSScriptRoot
cargo build --release --locked --example live
if ($LASTEXITCODE) { throw "live build failed" }
$library = '../target/Nefarius.ViGEm.Client.dll'
if ((Get-FileHash -LiteralPath $library).Hash -ne '4458301000B732D115521E99F9936F4EDB70D6CEB3036EF158715E0E6B8902E0') {
    throw 'Expected Nefarius.ViGEm.Client 1.21.256'
}
python -m PyInstaller --windowed --onedir --name AotakaLauncher --noconfirm --log-level WARN --distpath target/desktop --workpath target/package --specpath target --add-data "$PSScriptRoot/ti_frames.ps1:." --add-binary "$PSScriptRoot/target/release/examples/live.exe:." --add-binary "$PSScriptRoot/${library}:." launcher.py
if ($LASTEXITCODE) { throw "launcher build failed" }
