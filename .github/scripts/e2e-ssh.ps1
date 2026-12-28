# The same as e2e-ssh.sh, for the Windows runner: OpenSSH Server of Windows, run as a plain program.
#   e2e-ssh.ps1 <built chickenwing.exe>
param([Parameter(Mandatory)][string]$Binary)
$ErrorActionPreference = 'Stop'
$bin = (Resolve-Path $Binary).Path
$root = (Resolve-Path "$PSScriptRoot/../..").Path
$port = 20022
if (-not (Test-Path "$env:WINDIR\System32\OpenSSH\sshd.exe")) {
  Add-WindowsCapability -Online -Name 'OpenSSH.Server~~~~0.0.1.0' | Out-Null
}
$ssh = "$env:WINDIR\System32\OpenSSH"
$tmp = Join-Path $env:RUNNER_TEMP "e2e-ssh"
New-Item -ItemType Directory -Force $tmp | Out-Null
$fwd = $tmp.Replace('\', '/')
# (PowerShell 7 passes an empty argument as it is; '""' would be a passphrase of two quotes)
& "$ssh\ssh-keygen.exe" -q -t ed25519 -N '' -f "$tmp\host"
& "$ssh\ssh-keygen.exe" -q -t ed25519 -N '' -f "$tmp\key"
@"
Port $port
ListenAddress 127.0.0.1
HostKey $fwd/host
PidFile $fwd/sshd.pid
AuthorizedKeysFile $fwd/key.pub
StrictModes no
PasswordAuthentication no
AllowTcpForwarding yes
"@ | Out-File -Encoding ascii "$tmp\sshd_config"
@"
Host *
  User $env:USERNAME
  IdentityFile $fwd/key
  IdentitiesOnly yes
  BatchMode yes
  StrictHostKeyChecking no
  UserKnownHostsFile NUL
  LogLevel ERROR
"@ | Out-File -Encoding ascii "$tmp\config"
$sshd = Start-Process -PassThru -WindowStyle Hidden "$ssh\sshd.exe" -ArgumentList '-D', '-f', "$tmp\sshd_config", '-E', "$tmp\log"
try {
  Start-Sleep 2
  $env:PATH = "$ssh;$env:PATH" # the ssh most people on Windows have, not the one of Git
  $env:CW_E2E_SSHD = $port; $env:CW_E2E_CONFIG = "$tmp\config"; $env:CW_E2E_BIN = $bin
  cargo test --manifest-path "$root/src-tauri/Cargo.toml" --lib real_sshd -- --ignored --nocapture
  if ($LASTEXITCODE -ne 0) { Get-Content "$tmp\log"; exit 1 }
} finally { Stop-Process -Id $sshd.Id -Force -ErrorAction SilentlyContinue }
