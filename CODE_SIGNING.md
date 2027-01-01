# Code signing policy

This repository is the tmpk2027 fork of WinRust. Every build handed out from here is signed
by the fork maintainer in two ways:

- **Update manifests and the reviewed-mod list** are signed with the maintainer's ed25519
  key (`tools/winrust-sign`). The public half is `update-key.pub`, built into the installer
  and the mod store; the private half never enters the repository. An update whose
  `manifest.sig` does not verify against that key is refused, and a mod only shows
  "Checked by a moderator" when its bytes match the signed `mods/verified.txt`.
- **`WinRust.exe` itself** is Authenticode-signed (SHA-256) with the maintainer's own
  code-signing certificate, subject `CN=WinRust (tmpk2027), O=tmpk2027`, SHA-256
  fingerprint `BA:EB:23:E6:C5:B3:B0:2B:73:1B:06:77:EB:F6:AB:10:F0:6A:19:44:57:AF:23:8F:7A:EE:65:D9:8F:5D:5F:FF`.
  The signing step is `scripts/sign-exe.sh`, run by the maintainer on the built exe
  before it is handed out; `scripts/release.ps1` likewise refuses to publish an
  unsigned exe (it signs via a locally stored certificate named by
  `WINRUST_CODESIGN_THUMBPRINT`, or takes a pre-signed exe via `WINRUST_SIGNED_EXE`)
  and signs before the release manifest hashes the exe, so the signed bytes are what
  the manifest pins. CI artifacts themselves are unsigned: the private key is never
  put in CI or the repository, so a raw CI download is not a signed release.

**Status:** that certificate is self-signed, not issued by a CA Windows trusts by default,
so SmartScreen may still warn on a machine that has not imported the certificate
(`WinRust-signing.cer`, shipped next to the exe) into its trusted stores. A CA-issued
certificate (for example via the SignPath Foundation, if this fork is accepted) is still
wanted; until then the signature proves the exe is the maintainer's build and was not
changed after signing, and machines that trust the certificate verify it without warnings.

## Team

| Role | Who |
|---|---|
| Committers (write access) | [tmpk2027](https://github.com/tmpk2027) |
| Reviewers (changes from non-committers) | the committer above |
| Approvers (each signing request) | [tmpk2027](https://github.com/tmpk2027) |

## Privacy

WinRust has no telemetry, analytics or accounts. It connects to the network only as follows:

| When | Where | What for |
|---|---|---|
| The installer window opens, or you check for updates | GitHub (this repository's releases) | to see whether a newer version exists |
| Only when the user checks manually (the hourly task is disabled) | GitHub (this repository's releases) | manual update check |
| Windows reports that there is no internet, while the WinRust bar runs | TCP connection to `1.1.1.1` or `8.8.8.8`, port 443, no data sent | to check the network icon against reality |
| You open the mod store or install a mod | GitHub (`raw.githubusercontent.com`) | the mod list and mod files |
| You use the app store | GitHub for the app list and block list; the download address given in the app's manifest | to show and install community apps |
| You switch on Rusty lyrics and Spotify plays a song | [LRCLIB](https://lrclib.net) (`lrclib.net`) | the song's artist, title and length, to get its lyrics. Off until you switch it on |
| A mod that you installed asks for data | only the hosts named in the mod's `net:` permission | whatever the mod does |
| You set an upload address for screenshots | that address only | to upload your screenshot. Nothing is sent without it |
| You turn on the weekly `winget upgrade` | the sources configured in winget | to update your apps |

As with any web request, the servers above see your IP address. Their own privacy policies apply, for example [GitHub's](https://docs.github.com/en/site-policy/privacy-policies/github-general-privacy-statement).

Community `.txt` mods run arbitrary commands and can use the network in any way. Read a mod before you install it.

## System changes and removal

What each component changes in Windows is listed in the [README](README.md#what-gets-installed). Components can be removed in the installer or with `WinRust.exe uninstall <name>`. The exception is **purge**, which removes bundled Windows apps and cannot be undone.
