//! Constants and identities for the visible-barriers mod.
//!
//! Every value here is fixed at compile time so the mod's behavior is predictable
//! and testable without a running game.

/// The mod's unique identifier (matches the `id` in horizon-mod.toml).
pub const MOD_ID: &str = "visible_barriers";

/// The key for the toggle setting: whether invisible blocks are highlighted.
pub const SETTING_ENABLED: &str = "enabled";

/// Default value for the enabled toggle (off).
pub const SETTING_ENABLED_DEFAULT: bool = false;

/// The key for the color setting: the highlight color in 0xRRGGBB format.
pub const SETTING_COLOR: &str = "color";

/// Default highlight color (a soft red).
pub const SETTING_COLOR_DEFAULT: u32 = 0xFF3030;

/// The key binding identifier registered in Options > Controls.
pub const KEY_ID: &str = "toggle";

/// The default key binding (K key).
pub const KEY_DEFAULT: &str = "key.keyboard.k";

/// The label shown in the Controls menu (a translation key).
pub const KEY_LABEL: &str = "visible_barriers.key.toggle";

/// English text for the key label.
pub const KEY_LABEL_EN: &str = "Toggle invisible block visibility";

/// English text for the enabled setting label.
pub const SETTING_ENABLED_LABEL_EN: &str = "Highlight invisible blocks";

/// English text for the enabled setting tooltip.
pub const SETTING_ENABLED_TOOLTIP_EN: &str =
    "Draw barrier, structure void, light and moving piston blocks as colored boxes.";

/// English text for the color setting label.
pub const SETTING_COLOR_LABEL_EN: &str = "Highlight color";

/// English text for the color setting tooltip.
pub const SETTING_COLOR_TOOLTIP_EN: &str = "The color of the highlight boxes (0xRRGGBB).";

/// The translation keys for the setting labels and tooltips.
pub const SETTING_ENABLED_LABEL_KEY: &str = "visible_barriers.setting.enabled.label";
pub const SETTING_ENABLED_TOOLTIP_KEY: &str = "visible_barriers.setting.enabled.tooltip";
pub const SETTING_COLOR_LABEL_KEY: &str = "visible_barriers.setting.color.label";
pub const SETTING_COLOR_TOOLTIP_KEY: &str = "visible_barriers.setting.color.tooltip";

/// Blocks that are normally invisible but should be highlighted when enabled.
pub const TARGET_BLOCKS: &[&str] = &[
    "minecraft:barrier",
    "minecraft:structure_void",
    "minecraft:light",
    "minecraft:moving_piston",
];

/// Maximum render distance in blocks (squared for comparison).
pub const MAX_RENDER_DISTANCE_SQ: f64 = 4096.0; // 64 blocks

/// Maximum number of blocks to render per frame (budget enforcement).
pub const MAX_BLOCKS_PER_FRAME: usize = 512;

/// Number of quads per block (6 faces of a cube).
pub const QUADS_PER_BLOCK: usize = 6;

/// Maximum chunks to scan per tick (spread work across ticks).
pub const CHUNKS_SCANNED_PER_TICK: usize = 8;

/// Alpha byte for highlight quads (0x80 ≈ 50%, two overlapping faces read as solid).
pub const QUAD_ALPHA: u32 = 0x80;

/// The string `set_setting` keeps for a toggle's true state.
pub const TOGGLE_TRUE: &str = "true";

/// The string `set_setting` keeps for a toggle's false state.
pub const TOGGLE_FALSE: &str = "false";

/// The language code for the mod's runtime translations.
pub const TRANSLATION_CODE: &str = "en_us";

/// Returns the string `set_setting` keeps for a toggle state.
pub fn toggle_value(enabled: bool) -> &'static str {
    if enabled { TOGGLE_TRUE } else { TOGGLE_FALSE }
}

/// Returns whether a section palette entry names one of the target blocks.
/// Palette entries carry properties (`minecraft:oak_stairs[facing=north]`);
/// only the part before `[` identifies the block.
pub fn palette_entry_is_target(entry: &str) -> bool {
    let name = match entry.find('[') {
        Some(i) => &entry[..i],
        None => entry,
    };
    TARGET_BLOCKS.contains(&name)
}

/// Returns whether a section palette entry names a barrier block
/// (`minecraft:barrier`, possibly with properties).
pub fn palette_entry_is_barrier(entry: &str) -> bool {
    let name = match entry.find('[') {
        Some(i) => &entry[..i],
        None => entry,
    };
    name == "minecraft:barrier"
}
