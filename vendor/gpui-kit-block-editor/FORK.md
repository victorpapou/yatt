# Zadachnik fork of gpui-kit-block-editor

This directory is a fork of [`gpui-kit-block-editor`](https://github.com/nrf110/gpui-kit-block-editor)
0.1.0, taken from crates.io on 2026-12-08.

- Upstream commit: `68b331c671b7a177b233ca9f5092a57dea8042f4`
- Upstream crate: https://crates.io/crates/gpui-kit-block-editor/0.1.0
- License: Apache-2.0 (see `LICENSE-APACHE` and `NOTICE`, both retained unmodified)
- Upstream copyright: 2024–2026 Longbridge <https://longbridge.com>
- The incorporated native engine is derived from gpui-kit-markdown-editor 0.3.0;
  see `NOTICE`.

## Why this fork exists

The app needs behaviour the published API does not expose: per-task identity in
node attributes, removal of a multi-block selection from the host, drag
start/end observation for cross-column moves, and row chrome styled exactly to
the Sketch design. Wrapping the published crate cannot reach those internals.

## Changes

Every modified file carries a short `Zadachnik:` comment at the top, and each change
is listed here. Nothing has been changed yet in this initial import.

| Date | File | Change |
| --- | --- | --- |
| 2026-12-08 | — | Initial unmodified import of 0.1.0 |

## Redistribution

Apache-2.0 permits use in closed-source products. When shipping, keep this
notice, `LICENSE-APACHE`, and `NOTICE` in the application's third-party
notices. Modifications made here do not have to be published.
