# Items 6 to 8 of issue #976: a loopback-only sshd and a throwaway key with a passphrase.
# Needs an administrator. -Remove undoes everything except the Windows feature itself.
param([switch] $Remove)
$work = "$env:TEMP\climon2-probe-ssh"
$auth = 'C:\ProgramData\ssh\administrators_authorized_keys'
if ($Remove) {
    Stop-Service sshd -ErrorAction SilentlyContinue
    Remove-Item $auth, 'C:\ProgramData\ssh\sshd_config' -Force -ErrorAction SilentlyContinue
    Remove-Item $work -Recurse -Force -ErrorAction SilentlyContinue
    return
}
New-Item -ItemType Directory -Force $work | Out-Null
Disable-NetFirewallRule -Name 'OpenSSH-Server-In-TCP'
$config = Get-Content C:\Windows\System32\OpenSSH\sshd_config_default
@('Port 22022', 'ListenAddress 127.0.0.1') + $config | Set-Content C:\ProgramData\ssh\sshd_config -Encoding ascii
if (-not (Test-Path "$work\id_probe")) {
    & C:\Windows\System32\OpenSSH\ssh-keygen.exe -q -t ed25519 -N 'probe-passphrase' -C 'climon2-probe-976' -f "$work\id_probe"
}
Copy-Item "$work\id_probe.pub" $auth -Force
icacls $auth /inheritance:r /grant 'SYSTEM:F' 'BUILTIN\Administrators:F' | Out-Null
Start-Service sshd
Get-NetTCPConnection -LocalPort 22022 -State Listen | Select-Object LocalAddress, LocalPort
