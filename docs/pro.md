# Stackyard Pro

Stackyard is free and open source (AGPL-3.0). The official installer also carries
**Stackyard Pro**, a separate, closed module unlocked by a licence key. Built from this
repository, Stackyard has every free feature and no Pro ones.

## The Pro slot

| Here (public) | What the official build puts there |
| --- | --- |
| `crates/stackyard-pro`: a stub crate with no features | the Pro crate, same public items |
| `src/pro/index.tsx`: `PRO_INCLUDED = false`, empty `slots` | the Pro parts of the window |

- Tauri commands named `pro_…` go to `stackyard_pro::app::handler()`; the stub knows none.
- The window shows Pro parts through `<ProSlot name="…">` (src/components/ProSlot.tsx). With no
  Pro module the slot shows its fallback, usually nothing.
- The installers workflow (`release.yml`) can be called by the private Pro repository with
  `pro: true`. That run belongs to the Pro repository, so this repository needs no secret, and
  its own runs and pull requests from forks build the free app only.

## Licences

`stackyard-core/src/licence.rs` checks licence files offline with the licence server's public
key (Ed25519). A key (`SY-XXXX-XXXX-XXXX-XXXX`) is activated once per computer in
**Settings › Stackyard Pro**; the app checks in again every 7 days and keeps working offline for
30. Removing the key from a computer frees its place for another one.
