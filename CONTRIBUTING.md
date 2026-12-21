# Contributing to SecretAgentPacer

Thank you for your interest in contributing to SecretAgentPacer.

## License

The public source code in this repository is licensed under the **GNU General Public License v3.0 (`GPL-3.0-only`)**. See [`LICENSE`](LICENSE) for the full text.

## Contributor License Agreement (CLA) & Dual-Licensing Policy

By submitting a pull request, patch, or other contribution to this repository, you confirm that you have the right to submit the contribution and you agree to grant the copyright holder (`earv1`) a **perpetual, worldwide, non-exclusive, irrevocable, royalty-free license** to use, modify, sublicense, and distribute your contribution under both:

1. **GNU General Public License v3.0 (`GPL-3.0-only`)** for the public open-source distribution, and
2. **Separate commercial/proprietary terms**, including official Apple App Store distributions for **macOS, iOS, and watchOS**.

You retain copyright to your own contributions.

## Guidelines

- **Never commit credentials or secrets**: Do not include API keys, Bearer tokens, session cookies, JWTs, signing certificates, or personal configuration files in commits, tests, or pull requests.
- **Maintainer identity**: Keep public project attributions and references strictly to `earv1`.
- **Verification**: Run `swift test` and `swift build` before opening a pull request to ensure all checks pass.
