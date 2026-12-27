# Security Policy

## Trust Model

**eight-rs** is an offline audio plugin (AUv2, CLAP, VST3):

- **No network access:** The plugin makes no outbound or inbound network requests.
- **Local file parsing:** The only untrusted inputs the plugin parses are user-selected `.bin`/`.rom`/`.zip` EPROM files, `.syx`/`.mid` SysEx patch files, and DAW-persisted plugin state chunks.
- **Code signing:** Prebuilt macOS bundles built locally are ad-hoc signed rather than Apple-notarized.

## Supported Versions

Security fixes are applied to the latest release on `main`.

## Reporting a Vulnerability

If you discover a memory-safety issue (for example in the FFI bridge, `.syx` / EPROM parser, `.zip` extraction, or vendored `FSVR` integration), please do **not** open a public issue with exploit details.

Instead, report it privately via GitHub Security Advisories (**Security → Report a vulnerability** on this repository), including:

- Affected version or commit SHA
- Minimal reproducer (e.g. malformed `.syx`, `.zip`, or state payload)
- Operating system, host DAW, and plugin format (AUv2 / CLAP / VST3)

We aim to acknowledge reports within 72 hours and publish a fix with attribution (unless you prefer to stay anonymous).
