# Security

## Reporting a vulnerability

If you find a security problem in GFiles, please [report it privately](https://github.com/Musiker15/GFiles/security/advisories/new)
and don't write the details into a public issue. A fix comes with the next release, so please check first
that you have the latest version.

If the problem is in Glint's code (`crates/glint-*`) and also happens in Glint itself, please report it
[to Glint](https://github.com/shadijhade/glint/security/advisories/new) too.

## What GFiles takes from Glint

File operations, archives, previews, the bundled tools and the opt-in instant search service are Glint's code.
[docs/security.md](docs/security.md#whats-in-scope) explains how each of them is protected.

An update is installed only with our signature on it, made with a key that is in no repository
([docs/architecture/updates.md](docs/architecture/updates.md)). The programs themselves aren't code-signed yet, and GFiles
isn't in the Microsoft Store.

The instant search service is the same Windows service that an installed Glint uses. Turning it on or off in GFiles does
so for both.
