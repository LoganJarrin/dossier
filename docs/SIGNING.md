# Signing Dossier locally

## Why this matters

Dossier keeps your Google refresh tokens and API keys in the macOS login keychain. The keychain decides whether an app may read an item by looking at the app's code signature. When an app has no real signing certificate, macOS gives it an *ad-hoc* signature, which is just a hash of the compiled binary. That hash changes every time the app is rebuilt, so after every `pnpm ship` macOS sees a stranger asking for the items the previous build created. It then either shows a "Dossier wants to use your confidential information" prompt for each item, or refuses outright if the prompt is dismissed. In Dossier that looks like Google and Cal.com being "disconnected" even though nothing was deleted.

The fix is to sign every build with the same certificate. `scripts/ship.sh` tries two identities in order and uses the first one it finds in your keychain:

1. The identity named in the `DOSSIER_SIGN_IDENTITY` environment variable, usually an **Apple Development** certificate (see below for why that is the better choice).
2. A self-signed certificate called **Dossier Local Signing**.

When neither exists, the script prints a warning and leaves the ad-hoc signature in place, so the app still builds and runs; you just get the keychain prompts described above.

## Telling ship.sh which identity to use

`DOSSIER_SIGN_IDENTITY` holds the start of the identity's name exactly as `security find-identity` prints it, for example `Apple Development: Jane Doe (ABCDE12345)` or simply `Apple Development: Jane Doe`. The script matches it as a prefix against your valid code-signing identities, so it does not have to be the whole name. You can set it per run:

```sh
DOSSIER_SIGN_IDENTITY="Apple Development: Jane Doe" pnpm ship
```

To avoid typing it every time, put it in `personal/signing.env` at the root of the repository. The `personal/` folder is git-ignored, so nothing in it is ever committed. The script reads that file as a shell script, but only when the variable is not already set in your environment, so the file needs just one line:

```sh
DOSSIER_SIGN_IDENTITY="Apple Development: Jane Doe"
```

## Why an Apple Development certificate is the lasting fix

A self-signed certificate keeps the signature stable, but since macOS 10.12 each keychain item also carries a *partition list*. An app signed with an Apple-issued certificate is recorded by its Team ID, which every later build shares. A self-signed certificate has no Team ID, so the item is recorded against the exact build (its cdhash) and macOS asks again, once per item, after every `pnpm ship`. Dossier reads each item at most once per launch and waits 15 minutes after a denied prompt before asking again (`core::secrets`), so a launch asks at most once per item, but the per-ship prompts remain until the app is signed with a Team ID.

Any Apple ID can get an Apple Development certificate for free:

1. Open **Xcode → Settings → Accounts**, select your Apple ID, and click **Manage Certificates…**.
2. Click **+** and choose **Apple Development**. Close the window.
3. Run `security find-identity -v -p codesigning` and check that a line containing `Apple Development: …` is listed under valid identities.
4. Copy the quoted name from that line into `DOSSIER_SIGN_IDENTITY` as shown above.

After the first ship with that certificate the script prints `signing with '<your identity>' (Team ID) so keychain items stay unlocked across rebuilds`. Click **Always Allow** once per keychain item when macOS asks; later ships don't ask again.

## The self-signed fallback

If you don't want to use an Apple ID, a self-signed certificate in your login keychain still beats an ad-hoc signature, because at least the signer stays the same. Create it once:

1. Open **Keychain Access** (it is in `/Applications/Utilities`, or search for it with Spotlight).
2. In the menu bar choose **Keychain Access → Certificate Assistant → Create a Certificate…**.
3. In the **Name** field type exactly `Dossier Local Signing`. The ship script matches this name, so spelling and capitalisation matter.
4. Leave **Identity Type** set to **Self Signed Root**.
5. Change **Certificate Type** to **Code Signing**.
6. Leave **Let me override defaults** unticked and click **Create**. If macOS warns that the certificate is self-signed, click **Continue**.
7. Click **Done**. The certificate and its private key are now stored in your **login** keychain.

Then confirm the identity is usable for signing by running this in a terminal:

```sh
security find-identity -v -p codesigning
```

The output should include a line ending in `"Dossier Local Signing"`. If it shows the certificate but marks it as not valid, open Keychain Access, double-click the certificate under **My Certificates**, expand **Trust**, and set **Code Signing** to **Always Trust**.

With this identity, `pnpm ship` prints `signing with 'Dossier Local Signing'; macOS may ask once per keychain item after this ship`. The first time it signs, macOS also asks whether `codesign` may use the private key; choose **Always Allow** so later builds do not ask again.

## Using your own bundle identifier

The bundle identifier decides more than the app's name in macOS. Dossier derives its app data folder (`~/Library/Application Support/<bundle id>/`, where the database and `personal.toml` live), its keychain service name, its caches and its logs from it (`core::app_id`). The checked-in default is the `identifier` field in `src-tauri/tauri.conf.json`.

To build under your own identifier without editing a tracked file, create `src-tauri/tauri.local.conf.json` (git-ignored) containing only the field you want to change:

```json
{ "identifier": "com.example.dossier" }
```

`pnpm ship` notices the file, prints `merging src-tauri/tauri.local.conf.json`, and passes it to `tauri build` with `--config`, which merges it over `tauri.conf.json`. Only the ship script does this: `pnpm tauri dev` uses the checked-in identifier unless you pass `--config src-tauri/tauri.local.conf.json` yourself. Because the identifier moves the app data folder and the keychain service, a build with a different identifier starts with an empty database and no saved logins, and its `personal.toml` belongs in the folder named after that identifier.

## Checking the installed app

You can check the installed app at any time:

```sh
codesign -dv --verbose=2 /Applications/Dossier.app 2>&1 | grep -E 'Authority|Identifier'
```

It should report your signing identity as the first `Authority=` line and your bundle identifier as `Identifier=`. An ad-hoc build reports `Signature=adhoc` instead.

## The first launch after switching

Items that an earlier ad-hoc build created still list that old build as the only trusted app. The first time the newly signed Dossier reads one of them, macOS shows the usual prompt. Click **Always Allow** once per item (there is one for the Google client ID, one for the client secret, one per connected Google account, and one for each API key). With an Apple Development certificate those prompts do not come back on later builds.

If you would rather start clean, delete the old items first: open Keychain Access, search for your bundle identifier, delete what it finds, then save your keys again in Dossier under **Settings → Connected accounts** and reconnect your Google accounts.

## Checking that it worked

**Settings → Connected accounts** starts with a line that reads `Keychain: The keychain stored a test entry and read it back.` when everything is fine. If it instead says that macOS blocked Dossier from reading its saved login, the running build is not trusted for the items in your keychain; re-read the steps above and make sure the app in `/Applications` carries the authority you expect.

## Development builds

`pnpm tauri dev` produces a separate binary in `src-tauri/target/debug` that is still ad-hoc signed, so it is treated as yet another app and will prompt for keychain access. That is expected. If it becomes annoying, sign the debug binary by hand after it builds, using whichever identity you set up:

```sh
codesign --force --sign "Dossier Local Signing" src-tauri/target/debug/dossier
```

## Removing the certificate

If you ever want to remove an identity, delete it from **My Certificates** in Keychain Access (and clear `DOSSIER_SIGN_IDENTITY` if it named that one), then run `pnpm ship` again. When no identity is left, the script falls back to ad-hoc signing and prints its warning, and the keychain prompts described above return.
