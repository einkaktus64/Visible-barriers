# Visible Barriers

A native Horizon mod that draws Minecraft's normally invisible blocks as translucent,
depth-tested colored boxes — so you can finally see where the barriers, structure
voids and lights are — toggled from a single key.

## Features

- **Highlights invisible blocks** that the game renders nothing for:
  - `minecraft:barrier`
  - `minecraft:structure_void`
  - `minecraft:light`
  - `minecraft:moving_piston`
- **One-key toggle**, default **K** (`key.keyboard.k`). The binding is edge-triggered
  (one press = one toggle, holding does not repeat) and rebindable in
  **Options > Controls** under *Visible Barriers*. It stays inert while any screen —
  including chat — is open, so it never fires while you type.
- **Configurable highlight color** (default: soft red, `0xFF3030`) plus an on/off
  setting on the mod's page in **Options > Mods > Visible Barriers**. Both persist
  across restarts; the keybind writes the same setting the settings page edits.
- **Boxes, not overlays**: highlight quads are submitted through the game's own
  world draw context with depth testing, so terrain in front of a barrier hides it
  and the world's depth still cuts the highlight. Barrier blocks additionally get
  a **procedural 16×16 pixel-art texture** (red border, dark crimson shading,
  bright-red highlights, diagonal warning stripe on a near-black centre) mapped
  onto every face through a custom render pipeline — no external texture assets.
- **Bounded work**: at most 64 blocks of render radius, 512 highlighted blocks per
  frame (nearest first), and 8 chunk columns scanned per tick. The position cache
  updates from the game's chunk deltas and block-change events, so it stays exact
  without per-frame world scans.
- **Client-side only**: works in singleplayer and on multiplayer servers without
  changing any server state. The server never learns the mod is running.

## Installation

This is a **native mod**: the Horizon launcher compiles it on your machine against
the exact game build it pins.

1. Install the pinned mod tooling (once):

   ```sh
   HORIZON_REV="$(python3 -c 'import tomllib; print(tomllib.load(open("horizon-mod.toml", "rb"))["native"]["horizon"])')"
   cargo install --locked --git https://github.com/horizon-rust/horizon --rev "$HORIZON_REV" cargo-horizon-mod
   ```

2. Build the package:

   ```sh
   cargo horizon-mod build
   # -> target/horizon-mod/visible_barriers.hmod
   ```

   The pinned SDK pins its own Rust version; if the `rustc` on your `PATH` differs,
   install that one with `rustup toolchain install <version>` (the version is in
   `.horizon/sdk/sdk.json` under `toolchain.rust`).

3. Install through the Horizon launcher's **Mods** page (the launcher builds the mod
   for your instance; the first install shows a trust notice for native code), or
   copy `visible_barriers.hmod` into the game folder's `horizon-native-mods/`
   directory and enable it with a `mod.visible_barriers:true` line in
   `horizon-mods.txt`.

Then press **K** in-game (or rebind it in **Options > Controls**) and the barriers,
structure voids, lights and moving pistons near you turn into colored boxes. The
color is adjustable in **Options > Mods**.

## Development

```sh
cargo horizon-mod check     # fetches the pinned SDK into .horizon/ and validates
cargo fmt -- --check
cargo clippy --all-targets -- -D warnings
cargo test                  # 26 unit tests over the pure logic
cargo horizon-mod build     # the release .hmod
```

Tests cover the pure logic only — key-edge detection, the toggle's wire encoding,
chunk-column arithmetic, section scans, cache transitions, palette matching and
the render scratch-buffer reuse — because the SDK's fake host simulates neither
chunks nor settings.

## CI

`.github/workflows/build.yml` runs on pushes to `main`, pull requests and `v*` tags:

- installs `cargo-horizon-mod` pinned to the manifest's Horizon revision and runs
  `cargo horizon-mod check` (fetches the pinned SDK, validates the manifest and
  the API items used);
- `cargo fmt --check`, `cargo clippy -D warnings`, `cargo test`;
- release build (`cargo horizon-mod build`) plus a package check, uploaded as an
  artifact;
- **every validated push to `main` is released automatically**: the
  `auto-release` job bumps the manifest's patch version, commits the bump back
  (marked `[release-bot]`, which makes CI ignore that commit so it never loops),
  and tags it — the tag then publishes the release;
- on `v*` tags (automatic or cut by hand), verifies the tag matches the manifest
  version and publishes a GitHub Release with the `.hmod` and its SHA-256.

Runs are serialized per ref so two quick merges can't race the version bump.
Permissions are least-privilege: `contents: read` for the check job; only
`auto-release` (pushes the bump + tag) and `release` (creates the GitHub
Release) write.

## Limitations

- Highlights appear within one tick of a chunk loading or a block changing; the
  cache is never per-frame, so a freshly placed barrier can lag a frame behind.
- Only 512 highlighted blocks are drawn per frame, nearest to the camera first,
  within 64 blocks. Dense barrier fields far away are thinned.
- Highlight quads are best-effort: if the game's draw batch is full or a corner is
  non-finite, that frame's highlights are dropped rather than failing the render.
- Strings are English only (installed at client setup); other languages fall back
  to English until a resource pack or translation adds them.
- The barrier texture requires the mod's WGSL shader asset
  (`assets/visible_barriers/shaders/pipeline/barrier.wgsl`) to build. If the
  shader can't be compiled (missing file, GPU refusal), the pipeline is optional
  and barriers fall back to solid-color boxes instead of textured ones.
- The mod is inactive on the title screen and while reconfiguring; boxes appear
  only while a client world is open.
