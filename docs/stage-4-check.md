# Stage 4: the first release, prepared

Nothing has been released. This is what there is now, how far it was checked, and what is still missing.

| Part | What there is |
|---|---|
| Version | GFiles has its own, 0.1.0. The workspace keeps Glint's, which the shared service for instant search compares |
| Setup program | English and German, no administrator rights, about 25 MB ([README](../crates/fg-app/installer/README.md)) |
| Portable zip | Made from the setup, about 35 MB ([portable.md](portable.md)) |
| Updater | Glint's, as a crate of its own, with our address and key ([updates.md](architecture/updates.md)) |
| Release workflow | Builds, signs and packs from `main`. It is a dry run unless someone turns that off, and then it leaves a draft ([releasing.md](releasing.md)) |
| winget and Scoop | Manifests and the workflow that sends them on, once their secrets are set |
| CI | Packs the setup on each pull request, installs it on its machine, updates it and takes it off again |

Glint's crates changed in [patch 106](glint-patches.md).

## 1. Checked

- The updater's own tests, which came along from Glint, and new ones for what GFiles decides: whose releases, which copy
  updates itself, what is asked before an update ends the app, and that windows and dialogs of other processes count.
- Packing: the setup and the zip hold what they should, and Windows 10 has every function the programs import.
- Signing, with a throwaway key: `latest.json` and the signature hold under the check that the app makes, and a key that
  isn't the app's is refused.
- `winget validate` accepts the manifests.

A review of the whole stage by someone who hadn't written it found thirteen things, all fixed. The ones that mattered:

- A setup that ran out of disk space left no program that starts. The one from before is put back now.
- An update ended windows that the first one had opened, and the window that answers another program's dialog, without
  asking.
- With an update waiting, GFiles didn't come back after a new language was chosen.
- The first release would never have reached the Scoop bucket, and the workflow would have said that all was well.

## 2. Not checked yet

- The setup in use by a person. `scripts/test-installer.ps1` has installed it on CI's machine, brought it up to date four
  times, moved it to another folder and taken it off again, and everything it looks at was right. Nobody has clicked
  through its pages yet, and it hasn't run on Windows 10.
- An update from one released version to the next. That needs two releases.
- The release workflow beyond a dry run. That one built everything and signed the update with the real key.
- The portable zip on a second PC.

## 3. Worth knowing

- Until the first release a release build of GFiles finds nothing at the address it asks for updates. Debug builds never
  ask.
- The service for instant search trusts only Glint's key. GFiles can't update it silently and asks for approval.
- A copy that `scripts/install.ps1` built doesn't update itself. The setup program takes it over if it is in the usual
  folder.
- What is missing before the release is in the [roadmap](roadmap.md#before-the-first-release).
