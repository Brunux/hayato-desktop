# Wallpapers

Provenance manifest for the wallpaper sets shipped with Hayato OS `0.8.0`. Every one of the **17 built-in themes** in `rust/crates/hayato-theme/src/builtin/` ships exactly **3 landscape wallpapers** (51 theme wallpapers total), cycled via `Alt+Shift+W` (`hayato theme wallpaper next`).

Two non-theme images also live in `uis/sway/files/home/Pictures/Wallpapers/`:

- `hayato.png` — default brand wallpaper rendered from `brand/wallpaper.svg` by `scripts/make-brand.sh` (see [README.md](README.md)).
- `mountains.jpg` — lock screen photograph referenced by `sway-lock`.

Pictures imported from `omacom/omarchy` (branch `quattro`, MIT) record their upstream path. Entries marked *shipped* predate the import or carry no upstream URL in `scripts/fetch-wallpapers.py`.

## At a Glance

| Metric | Value |
|---|---|
| Built-in themes | **17** (`tokyo-night` default + 16 alternates, including `obsidian`) |
| Wallpapers per theme | **3** (51 total theme images) |
| Manifest script | `scripts/fetch-wallpapers.py` (`--check` validates 16 themes; see note below) |
| Procedural generator | `scripts/make-new-wallpapers.py` (8 procedural images; tested by `scripts/tests/test_wallpapers.py`) |
| Thumbnails | `scripts/generate-wallpaper-thumbnails.py` → `Pictures/Wallpapers/thumbnails/` |

> [!NOTE]
> `obsidian` is a built-in theme (`rust/crates/hayato-theme/src/builtin/obsidian.toml`) whose three wallpapers are committed under `uis/sway/files/home/Pictures/Wallpapers/` with distinct image files (not duplicates of `lumon` or `dracula`). They are not yet listed in `scripts/fetch-wallpapers.py`.

## Built-In Theme Wallpapers (17 Themes, 51 Images)

| Theme | File | Source |
|---|---|---|
| `tokyo-night` | `tokyo-night-sunset-lake.jpg` | `themes/tokyo-night/backgrounds/4-sunset-lake.webp` |
| `tokyo-night` | `tokyo-night-swirl-buck.jpg` | `themes/tokyo-night/backgrounds/3-swirl-buck.webp` |
| `tokyo-night` | `tokyo-night-winding-road.jpg` | `themes/tokyo-night/backgrounds/1-winding-road.webp` |
| `solarized` | `solarized-japan.jpg` | *shipped* |
| `solarized` | `solarized-nebula.jpg` | *shipped* |
| `solarized` | `solarized-zen-boat.jpg` | `themes/retro-82/backgrounds/5-zen-boat.webp` |
| `catppuccin` | `catppuccin-waves.jpg` | `themes/catppuccin/backgrounds/2-waves.webp` |
| `catppuccin` | `catppuccin-blue-eye.jpg` | `themes/catppuccin/backgrounds/3-blue-eye.webp` |
| `catppuccin` | `catppuccin-pastel-clouds.jpg` | `themes/lupine/backgrounds/03-pastel-clouds.webp` |
| `rose-pine` | `rose-pine-funky-shapes.jpg` | `themes/rose-pine/backgrounds/1-funky-shapes.webp` |
| `rose-pine` | `rose-pine-dot-map.jpg` | `themes/rose-pine/backgrounds/2-dot-map.webp` |
| `rose-pine` | `rose-pine-nature-of-fear.jpg` | `themes/miasma/backgrounds/01-nature-of-fear.webp` |
| `nord` | `nord-black-moon.jpg` | `themes/nord/backgrounds/0-black-moon.jpg` |
| `nord` | `nord-city-view.jpg` | `themes/nord/backgrounds/1-city-view.webp` |
| `nord` | `nord-night-hawks.jpg` | `themes/nord/backgrounds/2-night-hawks.webp` |
| `gruvbox` | `gruvbox-the-backwater.jpg` | `themes/gruvbox/backgrounds/1-the-backwater.jpg` |
| `gruvbox` | `gruvbox-village-square.jpg` | `themes/gruvbox/backgrounds/3-village-square.jpg` |
| `gruvbox` | `gruvbox-leaves.jpg` | `themes/gruvbox/backgrounds/5-leaves.jpg` |
| `everforest` | `everforest-tree-tops.jpg` | `themes/everforest/backgrounds/1-tree-tops.webp` |
| `everforest` | `everforest-mountain-horses.jpg` | `themes/jade-horse/backgrounds/01-mountain-horses.webp` |
| `everforest` | `everforest-carved-jade-horse.jpg` | `themes/jade-horse/backgrounds/03-carved-jade-horse.webp` |
| `kanagawa` | `kanagawa-wave.jpg` | `themes/kanagawa/backgrounds/1-kanagawa.jpg` |
| `kanagawa` | `kanagawa-ether.jpg` | `themes/solitude/backgrounds/4-ether.webp` |
| `kanagawa` | `kanagawa-new-horizons.jpg` | `themes/last-horizon/backgrounds/4-new-horizons.jpg` |
| `dracula` | `dracula-night.jpg` | *shipped* |
| `dracula` | `dracula-crowned.jpg` | `themes/miasma/backgrounds/02-crowned.webp` |
| `dracula` | `dracula-twisted-stairs.jpg` | `themes/vantablack/backgrounds/1-twisted-stairs.webp` |
| `one-dark` | `one-dark-space.jpg` | *shipped* |
| `one-dark` | `one-dark-on-pole.jpg` | `themes/solitude/backgrounds/1-on-pole.webp` |
| `one-dark` | `one-dark-eyed.jpg` | `themes/solitude/backgrounds/5-eyed.jpg` |
| `hackerman` | `hackerman-matrix.jpg` | *shipped* |
| `hackerman` | `hackerman-synth-scape.jpg` | `themes/hackerman/backgrounds/1-synth-scape.jpg` |
| `hackerman` | `hackerman-geometric.jpg` | `themes/hackerman/backgrounds/2-geometric.webp` |
| `lumon` | `lumon-severance.jpg` | *shipped* |
| `lumon` | `lumon-layers-deep.jpg` | `themes/vantablack/backgrounds/2-layers-deep.webp` |
| `lumon` | `lumon-layers-stacked.jpg` | `themes/vantablack/backgrounds/3-layers-stacked.webp` |
| `matte-black` | `matte-black-ship-at-sea.jpg` | `themes/matte-black/backgrounds/0-ship-at-sea.jpg` |
| `matte-black` | `matte-black-dark-waters.jpg` | `themes/matte-black/backgrounds/1-dark-waters.webp` |
| `matte-black` | `matte-black-dot-hands.jpg` | `themes/matte-black/backgrounds/2-dot-hands.webp` |
| `obsidian` | `obsidian-layers-deep.jpg` | *shipped* (OLED-tuned asset; not yet in `fetch-wallpapers.py`) |
| `obsidian` | `obsidian-twisted-stairs.jpg` | *shipped* (OLED-tuned asset; not yet in `fetch-wallpapers.py`) |
| `obsidian` | `obsidian-layers-stacked.jpg` | *shipped* (OLED-tuned asset; not yet in `fetch-wallpapers.py`) |
| `omacon` | `omacon-cosmic.jpg` | *shipped* |
| `omacon` | `omacon-nebula.jpg` | `themes/ethereal/backgrounds/1-cosmic.webp` |
| `omacon` | `omacon-glitter-glass.jpg` | `themes/retro-82/backgrounds/8-glitter-glass.webp` |
| `catppuccin-latte` | `catppuccin-latte-color-fade.jpg` | `themes/catppuccin-latte/backgrounds/1-color-fade.webp` |
| `catppuccin-latte` | `catppuccin-latte-cherry-blossom.jpg` | `themes/lupine/backgrounds/02-cherry-blossom-white.webp` |
| `catppuccin-latte` | `catppuccin-latte-abstract-wave.jpg` | `themes/lupine/backgrounds/05-abstract-wave.webp` |
| `flexoki-light` | `flexoki-light-orb.jpg` | `themes/flexoki-light/backgrounds/1-orb.webp` |
| `flexoki-light` | `flexoki-light-white.jpg` | `themes/white/backgrounds/1-white.webp` |
| `flexoki-light` | `flexoki-light-blue-wave.jpg` | `themes/lupine/backgrounds/04-elegant-blue-wave.webp` |

## Checking & Updating

```sh
# Verify the 16 themes tracked by fetch-wallpapers.py each have 3 files
python3 scripts/fetch-wallpapers.py --check

# Run procedural wallpaper generator tests
python3 -m unittest scripts/tests/test_wallpapers.py
```

## Rejected Sources

Pictures evaluated and excluded so they are not re-added:

| Source | Reason |
|---|---|
| `themes/tokyo-night/backgrounds/2-quattro.webp` | Audi Quattro with Audi, Castrol, and Michelin marks |
| `themes/tokyo-night/backgrounds/omarchy.webp` | Carries the omarchy wordmark |
| `themes/tokyo-night/backgrounds/5-omakub.webp` | Carries the omakub wordmark |
| `themes/tokyo-night/backgrounds/7-oma.webp` | Brand poster |
| `themes/tokyo-night/backgrounds/6-oma-cityscape.jpg` | Brand-named source, synthwave city |
| `themes/lumon/backgrounds/02-opinions-equally.webp` | Carries the OMARCHY wordmark |
| `themes/lumon/backgrounds/omarchy.webp` | Carries the omarchy wordmark |
| `themes/rose-pine/backgrounds/3-omarchy-plants.webp` | Carries the omarchy wordmark |
| `themes/catppuccin/backgrounds/1-totoro.webp` | Third-party character art |
| `themes/flexoki-light/backgrounds/2-omarchy.webp` | Carries the omarchy wordmark |

**Selection rule:** no wordmarks, logos, trademarks, brand names, or third-party character art. A wallpaper is a background, not an advertisement.
