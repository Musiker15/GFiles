# Making a release

A release is made by [release.yml](../.github/workflows/release.yml), which runs only when someone starts it. It leaves a
draft, and nothing reaches anyone before a person publishes that draft.

## The steps

1. Write the version into `crates/fg-app/Cargo.toml` and `crates/fg-shell/Cargo.toml`. Both need the same one. The version
   in the root `Cargo.toml` is Glint's and stays: the shared service for instant search compares it.
2. Give the version a section in [CHANGELOG.md](../CHANGELOG.md). It becomes the notes of the release. `npm run notes`
   shows them. Say the same shortly, in English and German, under `whatsNew` in
   [listing.json](../crates/fg-app/msix/listing.json) for the Microsoft Store. CI fails while that is about another version.
3. Bring both to `main` with a pull request.
4. Start the Release workflow from `main`. As it stands it is a **dry run**: it builds, signs and packs everything, checks
   that a second build [is the same](reproducible-builds.md), and keeps the files for a week as an artifact of the run. Try
   the setup from there, in a virtual machine.
5. Start it again without the dry run. It waits until CI has passed on the commit, then makes the draft.
6. Read the draft, and publish it. That creates the tag, every installed copy is offered the version within an hour, and
   [packages.yml](../.github/workflows/packages.yml) gives it to Scoop, winget and the Microsoft Store, if their secrets are set. Microsoft checks each version for the
   Store before it appears there, which takes hours to days.
   [The package's page](../crates/fg-app/msix/README.md) says how the first submission is made.

A release that went wrong is not replaced but followed: installed copies never go back to an older version.

GitHub holds to that as well, since the repository has immutable releases switched on (Settings → General → Releases).
Once a release from 0.2.2 on is published, nobody can change its files or move its tag, and the tag's name can't be used
again, even if the release is deleted. Its title and notes can still be edited. So look through the draft's files before
you publish it.

## What a release has

| File | For |
| :--- | :--- |
| `GFiles_<version>_x64-setup.exe`, `GFiles_<version>_arm64-setup.exe` | the updater, winget and Scoop |
| `GFiles-setup.exe`, `GFiles-setup-arm64.exe` | the same files, for links that always lead to the latest one |
| `GFiles_<version>_x64-setup.exe.sig`, `GFiles_<version>_arm64-setup.exe.sig` | the update signatures |
| `latest.json` | what installed copies read to find a newer version |
| `GFiles-portable.zip`, `GFiles-portable-arm64.zip` | [the portable GFiles](portable.md) |
| `GFiles_<version>_build.json`, `GFiles_<version>_arm64_build.json` | the versions of the tools, for whoever wants to [build the same files](reproducible-builds.md) |
| `GFiles_<version>.cdx.json`, `GFiles_<version>_arm64.cdx.json` | the bills of materials: every crate in the programs, with version and license, in the [CycloneDX](https://cyclonedx.org) format |
| `GFiles_<version>.intoto.jsonl` | the signed record of where the setup and the zip were built, the same that GitHub keeps |

`gh attestation verify <file> --repo Musiker15/GFiles` proves that the workflow built a file from this repository.
With `--bundle GFiles_<version>.intoto.jsonl` it reads the record from that file instead of asking GitHub for it.

### x64 and ARM

Each is built and packed on a machine of its own kind, `windows-latest` and `windows-11-arm`, and each is built twice. Both
write a `latest.json`, and `scripts/merge-feeds.mjs` makes one of them. An installed copy takes the setup for the processor of
its PC from it. So a GFiles for x64 on an ARM PC becomes the one for ARM with an update. Copies up to 0.4.0 only know the setup
for x64, and get there with the update after that. The setup for ARM leaves the file `had-arm` in GFiles' folder under
`%LOCALAPPDATA%`. A copy for x64 that finds it was put there on purpose, and stays x64.
Scoop goes on with the kind it installed first, so there it takes uninstalling and installing again.

The scripts work for the PC they run on. `GFILES_ARCH=arm64` has those that only pack do it for ARM.

## Secrets

They are secrets of the repository (Settings → Secrets and variables → Actions). A dry run works without any, and only one from `main` is signed.

| Secret | What it is | Without it |
| :--- | :--- | :--- |
| `TAURI_SIGNING_PRIVATE_KEY`, `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` | the update key and its password | no release is made |
| `SIGNPATH_API_TOKEN`, `SIGNPATH_ORGANIZATION_ID` | code signing by [SignPath](https://signpath.org), free for open source. It turned GFiles down in December 2026 because too few people know it yet, and takes a new application later (project `gfiles`, policy `release-signing`) | SmartScreen warns about the setup |
| `SCOOP_BUCKET_KEY` | the private half of a deploy key that may write to `Musiker15/scoop-bucket` | the manifest is put into the bucket by hand |
| `WINGET_TOKEN` | a classic token with the scope `public_repo` | the manifests are submitted with `wingetcreate` by hand |
| `PARTNER_CENTER_TENANT_ID`, `PARTNER_CENTER_CLIENT_ID`, `PARTNER_CENTER_CLIENT_SECRET` | a [Microsoft Entra application](../crates/fg-app/msix/README.md#later-versions) that may submit to the Microsoft Store | the package is uploaded in Partner Center by hand |

## The update key

Every installed copy takes an update only with a signature of this key, so it is made once, before the first release:

```powershell
npx @tauri-apps/cli signer generate --write-keys "$HOME\gfiles-update.key"
```

It asks for a password and writes two files. The text of `gfiles-update.key.pub` goes into `PUBLIC_KEY` in
`crates/fg-shell/src/updates.rs`, with a pull request. The text of `gfiles-update.key` and the password become the two
secrets above. Keep both in a password manager as well, because nobody can read a secret back from GitHub, and then
delete the files.

Whoever has the key can put a program on every PC with GFiles on it. If it is lost or gets out, the next release needs a
new one, and everyone has to download that release by hand.

## The keys for Scoop and winget

**Scoop.** A deploy key lets the workflow write to [Musiker15/scoop-bucket](https://github.com/Musiker15/scoop-bucket)
and nowhere else. It needs no password and no backup, because a new one takes a minute. (`cmd` is there because Windows PowerShell
loses the empty password.)

```powershell
cmd /c 'ssh-keygen -t ed25519 -N "" -C gfiles-packages -f "%USERPROFILE%\scoop-bucket-key"'
gh repo deploy-key add "$HOME\scoop-bucket-key.pub" -R Musiker15/scoop-bucket --allow-write --title "GFiles packages"
Get-Content -Raw "$HOME\scoop-bucket-key" | gh secret set SCOOP_BUCKET_KEY -R Musiker15/GFiles
Remove-Item "$HOME\scoop-bucket-key", "$HOME\scoop-bucket-key.pub"
```

**winget.** `wingetcreate` needs a [classic token](https://github.com/settings/tokens/new?scopes=public_repo&description=GFiles%20winget)
with the scope `public_repo` and nothing else. It can write to every public repository of its account, so give it a date
on which it ends, and make a new one then. This asks for the token:

```powershell
gh secret set WINGET_TOKEN -R Musiker15/GFiles
```

`wingetcreate` brings the fork [Musiker15/winget-pkgs](https://github.com/Musiker15/winget-pkgs) up to date first. With
this token it can't once Microsoft has changed a workflow there, and the job ends with "The forked repository could not be
synced". Sync the fork by hand before a release, or after that error, and then run the failed job again:

```powershell
gh repo sync Musiker15/winget-pkgs --source microsoft/winget-pkgs --branch master
```

Before that the job validates the manifests and installs GFiles with winget on its own machine. Afterwards it writes the
title and the description of the pull request and ticks the boxes of Microsoft's checklist that are true
(`scripts/winget-pull-request.mjs`). SmartScreen is off in that one step, as nobody could answer it there.

Microsoft's people look at the first pull request for a new package, which can take a few days.

## Trying it on your own PC

`node scripts/gpui-installer.mjs` builds everything and packs the setup, unsigned
([how, and what it installs](../crates/fg-app/installer/README.md)). `scripts/test-installer.ps1` installs a setup, updates
it and takes it off again. CI does that for each pull request. Don't run it on a PC that you still need.
