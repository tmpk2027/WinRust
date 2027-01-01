#!/bin/sh
# Signs a built WinRust.exe (Authenticode, SHA-256) with the fork maintainer's
# certificate and verifies the result. Every build handed out is signed this way;
# sign BEFORE hashing the exe into a release manifest (scripts/release.ps1), so the
# manifest pins the signed bytes. See CODE_SIGNING.md.
#
#   scripts/sign-exe.sh <unsigned.exe> <signed.exe>
#
# Keys live outside the repository in ~/.winrust/ (codesign.crt / codesign.key,
# plus bin/osslsigncode when osslsigncode is not on PATH). The private key never
# enters the repository. The certificate is self-signed: verification here trusts
# it explicitly, a stock Windows machine does not until WinRust-signing.cer is
# imported into its trusted stores.
set -eu
in=${1:?usage: sign-exe.sh <unsigned.exe> <signed.exe>}
out=${2:?usage: sign-exe.sh <unsigned.exe> <signed.exe>}
keys=${WINRUST_KEYS:-"$HOME/.winrust"}
tool=$(command -v osslsigncode || echo "$keys/bin/osslsigncode")
"$tool" sign -certs "$keys/codesign.crt" -key "$keys/codesign.key" \
    -h sha256 -n "WinRust" -i "https://github.com/tmpk2027/WinRust" \
    -in "$in" -out "$out"
"$tool" verify -CAfile "$keys/codesign.crt" -in "$out"
