# Security

## Reporting a vulnerability

If you find a security problem in GFiles, please [report it privately](https://github.com/Musiker15/GFiles/security/advisories/new)
and don't write the details into a public issue. A fix comes with the next release, so please check first
that you have the latest version.

If the problem is in Glint's code (`crates/glint-*`) and also happens in Glint itself, please report it
[to Glint](https://github.com/shadijhade/glint/security/advisories/new) too.

Only the latest release gets fixes.

## What happens with a report

1. The maintainer answers within 14 days, usually sooner, and says whether the problem could be reproduced.
2. You two talk in the private report on GitHub, about how bad it is and how to fix it. Nothing about it is public yet.
3. The fix is made in private, with a test where one is possible.
4. It comes with a new release, which copies from the setup program install by themselves.
5. After the release, a [security advisory](https://github.com/Musiker15/GFiles/security/advisories) says what the problem
   was, which versions have it and how bad it is. It names you as the one who found it, unless you don't want that. If the
   problem calls for a CVE number, the maintainer asks GitHub for one.

If it turns out not to be a security problem, the maintainer explains why, and it can go on as a normal issue.

## What GFiles takes from Glint

File operations, archives, previews, the bundled tools and the opt-in instant search service are Glint's code.
[docs/security.md](docs/security.md#whats-in-scope) explains how each of them is protected, and
[docs/threat-model.md](docs/threat-model.md) what GFiles defends against and what it doesn't.

An update is installed only with our signature on it, made with a key that is in no repository
([docs/architecture/updates.md](docs/architecture/updates.md)). The programs themselves aren't code-signed yet, and GFiles
isn't in the Microsoft Store.

The instant search service is the same Windows service that an installed Glint uses. Turning it on or off in GFiles does
so for both.
