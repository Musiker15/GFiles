# Patches to Glint

files-glint builds on [Glint](https://github.com/shadijhade/glint) and keeps Glint's crates unchanged, with the
exceptions listed here. Every patch is small, has its own commit, and is offered upstream where it would help Glint
too. When upstream is merged, this list is the checklist of what to carry forward.

## Crate patches

| # | Crate | File | What | Why | Offered upstream |
|---|---|---|---|---|---|
| 1 | glint-core, glint-explorer | `host.rs` (`identifier`, `set_identifier`), `platform/launch.rs` (`prefix_for`, `mutex_name`, `window_title`) | `set_identifier` lets an embedding app name its data folders; its single-instance mutex and listener title carry that identifier instead of `Glint` | Without it fg-app writes into Glint's `%APPDATA%` folder and hands its folders to a running Glint | not yet |
| 2 | glint-kit | `theme.rs` (`TokenHook`, `set_token_hook`, `apply`) | `apply` passes its tokens through a hook an app sets, after `Tokens::new` and before `over_picture` | `apply` rebuilds the tokens on every light/dark or accent change, so an app's palette would be lost without a way in | not yet |

## GPUI patches

Changes to the GPUI copy Glint vendors under `vendor/`. Kept apart because they belong to a third project.

| # | Crate | File | What | Why | Offered upstream |
|---|---|---|---|---|---|
