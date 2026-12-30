# The Microsoft Store package

GFiles as an MSIX package. The Store signs it, so it needs no certificate of ours, and keeps its copies up to date. It is
made like [Glint's](../../glint/msix/README.md), which is in the Store already.

> [!NOTE]
> GFiles isn't in the Store yet. Microsoft is still checking the first submission.

## Build it

```
npm run msix                # builds GFiles.exe and the service, and packs release/v<version>/GFiles_<version>_x64.msix
GFILES_ARCH=arm64 npm run msix -- --from <folder>   # the package for ARM, of an unpacked setup for ARM
npm run msix -- --try       # installs a test package, "GFiles (test)" in Start (needs Developer Mode)
npm run msix -- --untry     # takes it out, with everything it kept in the registry
```

It needs the Windows SDK, which Visual Studio's C++ tools bring. The other options are at the top of `scripts/msix.mjs`.
For a release, the [Store workflow](../../../.github/workflows/store.yml) packs it from the files in the released setup, so
both carry the same programs. CI installs a test package on every pull request and tries it (`scripts/test-msix.ps1`).

| File | What it is |
| :--- | :--- |
| `AppxManifest.xml` | the manifest; `scripts/msix.mjs` fills in the identity and the version |
| `store.json` | the identity from Partner Center (**Product management → Product identity**) and the Store ID |
| `listing.json` | the page in the Store: the description, the features and the pictures in English and German, and what's new |
| `icon.png` | the logo, 1024 px, from which `scripts/msix-assets.ps1` draws the tiles |

## How this copy differs from the setup's

- **The Store updates it.** It never looks for updates itself.
- **Win+E** comes from a helper. Windows keeps what a packaged app writes to the registry to itself, so File Explorer can't
  read there that the key is GFiles'. The helper takes the key itself. It is a startup task of the package
  (`GFilesWinE`), off until someone turns on **Settings → Advanced → Win+E opens GFiles**.
- **`gfiles` in the terminal** needs no switch. The package has a second application for it, which isn't in the Start menu,
  since `gfiles.exe` is a console program. The app itself has the alias `gfiles-app.exe`, for the Jump List and for that
  command.
- **Nothing else in File Explorer.** *Open in GFiles* and opening folders by default need the setup's copy, for the same
  reason.
- **Start with Windows** is a startup task too (`GlintTray`, the name Glint's code has for it). Once Windows' **Startup
  apps** has turned one off, only they can turn it on again.
- **Settings and tags** are in the folder of the package, and go with it when it is uninstalled. On a PC where the setup's
  copy has made its folders (`dev.musiker15.gfiles` in `%APPDATA%` and `%LOCALAPPDATA%`), both copies use those.
- **New files directly in `%APPDATA%` or `%LOCALAPPDATA%`** are only there for GFiles. [More about that](#appdata)
- **Fonts and compatibility settings** that it sets for one person don't reach Windows, as they are in the registry.
- It needs Windows 10 2004 or later. The setup's copy starts with 1809.

## The capability

The package has one that is restricted: `runFullTrust`, as GFiles is a desktop program and not a UWP app. Partner Center asks
for the reason on **Submission options**:

> GFiles is a desktop file manager, a native Win32 program written in Rust, not a UWP app. It needs full trust to work with
> files as File Explorer does: list, copy, move, rename and delete them in any folder the person may open, use the Recycle
> Bin and Undo, show Windows' own right-click menu and Properties window, and start other programs with a file. It runs with
> the rights of the person who started it.

It had `unvirtualizedResources` as well, which would have turned off what the next section describes. Microsoft refused it
twice in December 2026 (policy 10.6.3). [Its page](https://learn.microsoft.com/windows/apps/package-and-deploy/app-capability-declarations)
says that it is for certain games, so don't ask for it again without something new to say.

## AppData

Windows gives a packaged app a private layer over `%APPDATA%` and `%LOCALAPPDATA%`. This is what it does, measured on Windows
Server 2022 and 2025 with GFiles 0.3.0:

| What GFiles does | Where it ends up |
| :--- | :--- |
| Makes, copies or moves something directly into `%APPDATA%` or `%LOCALAPPDATA%` | in the package's folder, `%LOCALAPPDATA%\Packages\<family>\LocalCache`: other programs don't see it, and it goes when GFiles is uninstalled |
| The same in a folder in there that exists already | in that folder, for everyone |
| Changes, renames or deletes what is there | there, for everyone |
| Anything in `LocalLow` or `%TEMP%` | there, for everyone |

The programs that GFiles starts run outside the package, with the real folders and the real registry. The description in
`listing.json` says so to whoever installs it, and CI checks it on every pull request.

## The first submission

It is made by hand on [Partner Center](https://partner.microsoft.com/dashboard), as the API can only copy an earlier one:

1. Run the **Store** workflow with the released version. Its artifact is the package to upload.
2. Fill in the rest: the reason above, free, the category *Utilities & tools → File managers*, the age rating, the words and
   pictures of `listing.json`, and `https://github.com/Musiker15/GFiles/blob/main/docs/privacy.md` as the privacy policy.

The words mustn't send anyone to a copy from elsewhere, not even by naming the setup program: Microsoft refuses that
(policy 10.1.5).

## Later versions

`npm run store` sends a package through the [Microsoft Store submission
API](https://learn.microsoft.com/windows/uwp/monetize/create-and-manage-submissions-using-windows-store-services):

```
npm run store                          # says what the Store has and what would change, and sends nothing
npm run store -- --submit              # sends the package and what's new
npm run store -- --submit --listing    # sends the description, the features and the pictures too
npm run store -- --status              # says where the last submission is
```

Publishing a release does this by itself: the Store workflow sends the package, what's new and the page's words and pictures.
It can be started by hand with the same modes. If Microsoft is still checking the version before, it stops and says so. It
needs a Microsoft Entra application, and only packs until that is there:

1. In Partner Center's **Account settings → Tenants**, create a Microsoft Entra ID directory, or associate one.
2. In **Account settings → User management**, add a Microsoft Entra application with the **Manager** role.
3. Copy its tenant ID and its client ID, and add a key. The key is shown once, and it expires after a time.
4. Set `PARTNER_CENTER_TENANT_ID`, `PARTNER_CENTER_CLIENT_ID` and `PARTNER_CENTER_CLIENT_SECRET` as Actions secrets of the
   repository.
