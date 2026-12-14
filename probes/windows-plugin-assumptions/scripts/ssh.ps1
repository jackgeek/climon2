# Items 6 to 8 of issue #976. Run it through a hidden console, after ssh-setup.ps1.
#   pwsh -File ssh.ps1 -Phase askpass | agent | no-agent | cred | after-reboot
param([Parameter(Mandatory)] [string] $Phase)
$root = Split-Path -Parent $PSScriptRoot
$probe = Join-Path $root 'target\release\plugprobe.exe'
$out = Join-Path $root 'results\ssh'
New-Item -ItemType Directory -Force $out | Out-Null
$work = "$env:TEMP\climon2-probe-ssh"
$ssh = 'C:\Windows\System32\OpenSSH\ssh.exe'
& $ssh -V 2> (Join-Path $out 'ssh-version.txt')
function Connect([string] $Name, [string] $Options, [string] $Remote = 'echo connected', [string] $Known = "$work\known_hosts") {
    $cmd = "`"$ssh`" -F none -p 22022 -i $work\id_probe -o IdentitiesOnly=yes -o UserKnownHostsFile=$Known " +
        "-o GlobalKnownHostsFile=$work\none $Options $env:USERNAME@127.0.0.1 $Remote"
    & $probe run --label "ssh/$Name" --end job --timeout 90 -- --scenario provider --exe $ssh --cmd $cmd `
        --log (Join-Path $out $Name) --wait-ms 40000 --stop wait --askpass `
        --answer 'continue connecting=yes' --answer 'passphrase=probe-passphrase' > (Join-Path $out "$Name.jsonl")
}
function Agent([string] $Name) {
    & C:\Windows\System32\OpenSSH\ssh-add.exe -l *> (Join-Path $out "$Name.txt")
    "exit $LASTEXITCODE; service: $((Get-Service ssh-agent).Status), $((Get-Service ssh-agent).StartType)" | Add-Content (Join-Path $out "$Name.txt")
}
switch ($Phase) {
    'askpass' {
        Remove-Item "$work\known_hosts" -ErrorAction SilentlyContinue
        Agent 'askpass-0-agent-state'
        Connect 'askpass-1-unknown-host-and-passphrase' ''
        Connect 'askpass-2-known-host-passphrase-only' ''
        Connect 'askpass-3-fresh-host-file' '' 'echo connected' "$work\known_hosts-2"
    }
    'agent' {
        Agent 'agent-0-before'
        Connect 'agent-1-first-adds-the-key' '-o AddKeysToAgent=yes'
        Agent 'agent-2-after-first'
        Connect 'agent-3-second-asks-nothing' '-o AddKeysToAgent=yes'
    }
    'after-reboot' {
        Start-Service sshd   # Manual start: it does not come back by itself
        Agent 'reboot-0-agent-state'
        Connect 'reboot-1-asks-nothing' '-o AddKeysToAgent=yes'
    }
    'no-agent' {
        Agent 'no-agent-0-state'
        Connect 'no-agent-1-connects-and-asks' '-o AddKeysToAgent=yes'
    }
    'cred' {
        & $probe cred > (Join-Path $out 'cred-desktop-session.jsonl')
        Connect 'cred-over-ssh' '' "$probe cred"
        Connect 'cred-over-ssh-whoami' '' 'whoami /groups /fo csv'
    }
}
