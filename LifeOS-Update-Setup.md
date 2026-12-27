# LifeOS in-app updates — setup state

Auto-update is set up. The only remaining gate for the first
release is the version tag, which goes out only when the owner
says "release".

## Current state (2026-12-27)

- Signing keypair exists on the owner's Windows PC at
  `D:\Bishant\Documents\LifeOs\signing\` (`lifeos.key` private,
  `lifeos.pub` public). It was generated there and has never
  left that machine except into the GitHub Actions secret.
- The public key is baked into the app
  (`crates/sutra-native/src/update.rs`, `UPDATE_PUBKEY_B64`).
  Downloads whose minisign signature does not verify against it
  are deleted and never installed.
- The `RELEASE_SIGNING_KEY` Actions secret is set on
  `applish101-eng/Task-App` from the Windows machine.
- `.github/workflows/release.yml` triggers on a `v*` tag: it
  builds the Windows exe, writes a SHA-256 checksum file, signs
  with minisign using the secret, and publishes a GitHub Release
  with exactly `LifeOS-Windows.exe`, `.sha256` and `.minisig`.
  The workflow refuses a tag that does not match the Cargo
  workspace version.
- Source version is 0.1.1. The exe currently installed on the
  Windows PC still reports 0.1.0 (it predates the version bump),
  so the first release must be tagged v0.1.1 or higher for the
  app to offer it — the updater never downgrades and never
  offers the same version.

## How an update reaches the app

Settings > Updates shows the current version. "Check for
updates" asks GitHub Releases for the latest version; "Check
automatically" is off by default. Nothing downloads until
Update is clicked. Before installing, pending edits are saved
and the database is backed up; the previous exe is kept and
restored if the new one fails to start. The vault and app data
folder are never touched, and the database is never reset.
Offline or failed checks stay quiet. A check sends no vault
data, and the app contains no GitHub token.

## Security rules (permanent)

- Never commit `lifeos.key`. Never paste it into chat. It lives
  only on the Windows PC (backed up privately by the owner) and
  in the `RELEASE_SIGNING_KEY` Actions secret.
- If the private key is ever lost, updates stop: a new keypair
  would need a new public key baked in and one manual exe
  install to bootstrap trust again. Keep the backup safe.
- If the private key is ever exposed, rotate it the same way
  before releasing anything else.

## Releasing

1. Bump the Cargo workspace version, commit, push to master.
2. Owner says "release".
3. Tag `v<version>` and push the tag. The workflow does the
   rest; verify the release carries all three assets.
