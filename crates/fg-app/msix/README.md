# The Microsoft Store package

GFiles as an MSIX package. The Store signs it, so it needs no certificate of ours, and keeps its copies up to date. It is
made like [Glint's](../../glint/msix/README.md), which is in the Store already.

> [!NOTE]
> GFiles isn't in the Store yet. Partner Center has the name and the identity, and the first submission comes next.

## Build it

```
npm run msix                # builds GFiles.exe and the service, and packs release/v<version>/GFiles_<version>_x64.msix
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
- **Nothing else in File Explorer.** *Open in GFiles* and opening folders by default need the setup's copy, for the same
  reason.
- **Start with Windows** is a startup task too (`GlintTray`, the name Glint's code has for it). Once Windows' **Startup
  apps** has turned one off, only they can turn it on again.
- **Settings and tags** are where the setup's copy has them, `dev.musiker15.gfiles` in `%APPDATA%` and `%LOCALAPPDATA%`.
  Someone who changes from one copy to the other keeps everything, and uninstalling leaves these folders.
- It needs Windows 10 2004 or later. The setup's copy starts with 1809.

## The two capabilities

Both are restricted: Partner Center asks for a reason on **Submission options**, and Microsoft decides.

- **`runFullTrust`.** GFiles is a desktop program, not a UWP app.
- **`unvirtualizedResources`.** Without it Windows puts every new file under `AppData` into a folder of the package that no
  other program sees, and deletes it with the app. In a file manager that would be data loss: someone copies a file into
  `%APPDATA%`, and it is neither where they put it nor there after uninstalling. Files, a file manager in the Store, has the
  same capability for the same reason. On Windows 11 the manifest also names two registry keys, for fonts that are installed
  for one person and for a program's compatibility settings. Everything else in the registry stays the package's, so nothing
  is left behind when it goes.

What to write there:

> GFiles is a file manager. People use it to copy, create and edit files in any folder they may write to, including
> AppData. With file system virtualization on, those files would be redirected to a private location, invisible to the
> programs they are meant for, and removed when GFiles is uninstalled. The two registry keys are used only when a person
> installs a font for themselves or changes a program's compatibility settings in the Properties window. Files Community's
> "Files" uses the capability for the same purpose.

If Microsoft says no, take out the capability, the two elements under `Properties` and their namespaces, and give the
package a data folder of its own, as Glint has.

## The first submission

It is made by hand on [Partner Center](https://partner.microsoft.com/dashboard), as the API can only copy an earlier one:

1. Run the **Store** workflow with the released version. Its artifact is the package to upload.
2. Fill in the rest: the reasons above, free, the category *Utilities & tools → File managers*, the age rating, the words and
   pictures of `listing.json`, and `https://github.com/Musiker15/GFiles/blob/main/docs/privacy.md` as the privacy policy.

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
