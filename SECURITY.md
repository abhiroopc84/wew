# Security Policy

## Supported versions

Security fixes are provided for the latest released version of wew.

| Version | Supported |
| --- | --- |
| 1.0.x | Yes |
| < 1.0 | No |

## Reporting a vulnerability

Please **do not** report security vulnerabilities through public GitHub issues, discussions or pull requests.

Instead, report them privately using GitHub's private vulnerability reporting:

1. Go to the [Security Advisories page](https://github.com/abhiroopc84/wew/security/advisories) of this repository.
2. Click **Report a vulnerability**.
3. Describe the issue, the affected version and platform, and the steps to reproduce it.

If you cannot use GitHub Advisories, contact the maintainer [@abhiroopc84](https://github.com/abhiroopc84) directly on GitHub to arrange a private channel.

### What to include

- A clear description of the vulnerability and its impact.
- The wew version (`wew --version` or the installer version) and operating system.
- Step-by-step reproduction instructions or a proof of concept.
- Any suggested fix or mitigation, if you have one.

## What to expect

- We aim to acknowledge reports within a few days and keep you updated while we investigate.
- If the report is accepted, we will prepare a fix, credit you in the release notes and the advisory unless you prefer to stay anonymous, and coordinate disclosure with you.
- Please give us a reasonable amount of time to release a fix before disclosing the issue publicly.

## Scope

In scope:

- The wew application on Windows, macOS and Linux (`src/`).
- The Windows installer (`installer/`, `build-installer.ps1`), installation scripts and packaging scripts (`packaging/`).
- The CI/CD workflow in `.github/workflows/`.

Out of scope:

- Vulnerabilities in third-party dependencies or in Rune itself — please report those upstream to the respective project.
- Issues that require an attacker to already have local administrator/root access or the ability to modify the user's own files.
- Missing hardening that has no realistic security impact (for example, the app not being notarized or signed on macOS).
- Feature requests and non-security bugs — use the regular issue tracker for those.

## Safe harbor

We support safe harbor for security researchers who make a good-faith effort to follow this policy, avoid privacy violations, data destruction and service disruption, and only test against their own installations.
