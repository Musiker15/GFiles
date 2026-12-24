# Security

## Reporting a vulnerability

GFiles has no release yet and its repository is private. If you have access and find a security problem, contact
[@Musiker15](https://github.com/Musiker15) directly and don't write the details into an issue. Private vulnerability
reporting will be switched on before the repository goes public.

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
