# Contributing to SecretAgentPacer

Thank you for your interest in contributing to SecretAgentPacer.

## License

The public source code in this repository is licensed under the **GNU General Public License v3.0 (`GPL-3.0-only`)**. See [`LICENSE`](LICENSE) for the full text.

## Contributor License Agreement (CLA) & Dual-Licensing Policy

External pull requests require signing the [**Contributor License Agreement (`CLA.md`)**](CLA.md) once before merge.

Under [`CLA.md`](CLA.md), you retain copyright to your own contributions and grant the copyright holder (`earv1`) a **perpetual, worldwide, non-exclusive, no-charge, royalty-free, irrevocable copyright and patent license** to use, modify, sublicense, distribute, and relicense your contributions under both:

1. **GNU General Public License v3.0 (`GPL-3.0-only`)** for the public open-source distribution, and
2. **Commercial, proprietary, or app-store terms**, including official Apple App Store distributions for **macOS, iOS, and watchOS** and direct commercial sales.

### How to Sign

On your first pull request, the CLA Assistant GitHub Action bot will post a comment linking to [`CLA.md`](CLA.md) and hold the CLA status check until you reply once with:

```text
I have read the CLA Document and I hereby sign the CLA
```

Your signature is recorded in `signatures/cla.json` on the `cla-signatures` branch, and future pull requests from the same GitHub account pass automatically.

## Guidelines

- **Never commit credentials or secrets**: Do not include API keys, Bearer tokens, session cookies, JWTs, signing certificates, or personal configuration files in commits, tests, or pull requests.
- **Maintainer identity**: Keep public project attributions and references strictly to `earv1`.
- **Verification**: Run `swift test` and `swift build` before opening a pull request to ensure all checks pass.
