# LifeOS in-app updates — one-time setup

The updater is built (Settings → Updates). It checks GitHub
Releases on your public repo `applish101-eng/Task-App` — no
token in the app, no vault data sent, nothing downloads until
you click **Update**.

One thing is missing on purpose: the **signing key**. Every
release must be signed so LifeOS can prove an update really
came from you. The app currently holds a placeholder key that
can never verify anything, so it refuses to download updates
until the real key is in. Only you can create that key — here
is the whole setup, about ten minutes, once.

## What only you can do

### 1. Create the keypair (on your Windows PC)

1. Download **minisign 0.11 for Windows**:
   `https://github.com/jedisct1/minisign/releases/download/0.11/minisign-0.11-win64.zip`
   (pinned version — the app's verifier expects this format;
   do not use a newer one for now).
2. Unzip it somewhere, open PowerShell in that folder, and run:

   ```powershell
   .\minisign.exe -G -W -p lifeos.pub -s lifeos.key
   ```

   This makes two files:
   - `lifeos.pub` — the **public** key. Safe to share.
   - `lifeos.key` — the **private** key. Anyone holding this
     file can sign fake LifeOS updates. Never send it to
     anyone, never commit it, never paste it in chat. The
     `-W` means no password on the file itself, so treat the
     file like a password.

3. Keep a backup copy of `lifeos.key` somewhere safe (USB,
   password manager attachment). If you lose it, future
   updates cannot be signed for apps already installed —
   you would have to send a new exe by hand once, with a new
   key inside.

### 2. Give Spark the public key

Open `lifeos.pub` in Notepad. It has two lines; the second
line is one long code starting with `RW`. Paste **that line**
to Spark in chat and say it is the update public key. Spark
puts it in the app (replacing the placeholder) and sends you
a new exe. That exe is the first one that can update itself.

### 3. Put the private key in GitHub (Actions secret)

1. Open your repo on GitHub: `applish101-eng/Task-App`
2. **Settings → Secrets and variables → Actions → New
   repository secret**
3. Name: `RELEASE_SIGNING_KEY`
4. Value: open `lifeos.key` in Notepad, copy **the whole
   file** (both lines), paste it as the value.
5. Save. GitHub never shows it again — that is normal. The
   release workflow reads it only while signing.

Do not put `lifeos.key` in the repo itself, in any file, ever.

## Releasing (after setup)

Nothing is pushed or released until you say **"release"**.

When you say it, Spark will:

1. Bump the version (one place: the Cargo workspace version),
2. push, and tag it, e.g. `v0.2.0`,
3. GitHub Actions builds the Windows exe, makes its SHA-256
   checksum, signs it with `RELEASE_SIGNING_KEY`, and
   publishes the release with three files:
   `LifeOS-Windows.exe`, `LifeOS-Windows.exe.sha256`,
   `LifeOS-Windows.exe.minisig`.

Your installed LifeOS then sees it in Settings → Updates
(and a dot on the settings gear). Clicking **Update**
downloads it, checks the checksum and signature, and offers
**Restart now** or **Later**. Restarting saves pending
edits, backs up the database first (in the data folder's
`backups/`), keeps the previous version beside the new one
as `LifeOS.previous.exe`, and puts the old version back
automatically if the new one fails to start. Your vault and
data are never touched.

The first release should be a version **higher** than the
exe you have installed (currently 0.1.0), or the app will
correctly say you are already up to date.

## If something goes wrong

- **"Updates are not set up yet"** — the placeholder key is
  still in your build; step 2 above has not happened yet.
- **Checksum or signature failed** — the download was damaged
  or not signed by your key. LifeOS deletes it and keeps
  your current version. Nothing to fix on your side; tell
  Spark.
- **"Cannot write in its own folder"** — LifeOS is in a
  read-only folder (e.g. Program Files without admin).
  Move the exe to a folder you own and run it from there.
- **New version failed to start** — LifeOS restores the
  previous version by itself and relaunches it.
