# omarchy-screensaver

The [Omarchy](https://omarchy.org) screensaver: a native Wayland overlay on every display that plays Grid with the stock logo or animates custom branding with [ttfx](https://github.com/omacom/ttfx) effects. A key press, click, scroll or mouse movement dismisses it.

## In Omarchy

Omarchy installs it as the `omarchy-screensaver` package, at `/usr/lib/omarchy-screensaver/omarchy-screensaver`, and starts it through `omarchy-launch-screensaver`, both when the session goes idle and from _System > Screensaver_. It:

- uses Grid for the stock Omarchy wordmark and the bundled fallback. Custom text in `~/.config/omarchy/branding/screensaver.txt` keeps its random text effects
- stays off while the `screensaver-off` toggle is set (`omarchy toggle screensaver`), or while the session is locked
- maps one layer surface per display under the namespace `org.omarchy.screensaver`, which is how Omarchy's tools find it
- runs one instance at a time, and on Hyprland hides the cursor while it is up and restores it when it exits
- appears and disappears at once, exiting on input, `SIGTERM`, `SIGINT`, `SIGHUP` or `SIGQUIT`

## Grid

Grid is a silent 30-second loop. The logo unfolds into an 81 × 19 grid, shows a tiled desktop and twelve theme palettes, then rises into columns and folds back into a square. The desktop is an illustration. All displays share a clock and fit the artwork to their own dimensions. Rust draws directly into the existing Wayland buffers at up to 30 fps.

Try it with `make run RUNFLAGS="--effect grid"`. Use `--random-effect` for the previous rotation of text effects. In Omarchy, *Appearance > Branding > Screensaver > Restore Default* returns to Grid.

## Options

```bash
omarchy-launch-screensaver [force] [options]
```

- `force`: start even when the toggle is set or the session is locked
- `--input PATH`: draw this file instead of the branding text
- `--effect grid`: show Grid even with custom branding
- `--effect NAME`: pin a ttfx effect (`ttfx --help`)
- `--random-effect`: pick random ttfx effects even with the stock logo
- `--include-effects LIST`, `--exclude-effects LIST`: narrow the random pick
- `--seed N`: repeat the same effect and animation
- `--headless --frames N --cols N --rows N`: exercise the text renderer without a display
- `--headless --effect grid --frames 900`: render one loop at 960 × 540 without a display

`--help` lists the rest.

## Build and test

Building needs Rust, `pkg-config` and libxkbcommon. Running it needs a compositor with `wlr-layer-shell`, such as Hyprland, and a monospace font: JetBrains Mono Nerd Font, or the closest monospace font `fc-match` finds.

```bash
make                                  # build/rust/release/omarchy-launch-screensaver
make check                            # the test suite; needs no compositor
make benchmark                        # render benchmark, checked byte-for-byte against a full redraw
make install PREFIX="$HOME/.local"    # as $PREFIX/bin/omarchy-launch-screensaver, outside Omarchy's package
```

To release, bump the version in `Cargo.toml`, run `cargo update -p omarchy-launch-screensaver` so `Cargo.lock` agrees, commit both, tag `v<version>`, and publish a GitHub release for the tag that is neither a draft nor a prerelease. omarchy-pkgs picks up new releases and builds the package from source. [LEARNINGS.md](LEARNINGS.md) explains how rendering and presentation work.

## Credits

Written by [Tobi Lütke](https://github.com/tobi). Built on [ttfx](https://github.com/omacom/ttfx), [Smithay Client Toolkit](https://github.com/Smithay/client-toolkit) and [fontdue](https://github.com/mooman219/fontdue).

Grid uses the [Omarchy wordmark](https://github.com/omacom/omarchy/blob/02e76235e87652723ee6de22df2f17e2787d2ae7/logo.txt) and [theme colours](https://github.com/omacom/omarchy/tree/02e76235e87652723ee6de22df2f17e2787d2ae7/themes) under the [Omarchy licence](LICENSE).

MIT; see [LICENSE](LICENSE).
