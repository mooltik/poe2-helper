#![allow(dead_code)]
// Offsets for Path of Exile 2 v1.0 (from GameHelper2Fork / GameOffsets)

pub const TOTAL_GAME_STATES: usize = 13;

// GameStateOffset
pub const GAME_STATE_CURRENT_PTR_VEC: usize = 0x10;
pub const GAME_STATE_STATES_ARRAY: usize = 0x50; // 13 * 16 bytes (StdTuple2D<u64>)

// InGameStateOffset
pub const INGAME_AREA_INSTANCE: usize = 0x290;
pub const INGAME_MOUSE_OVER_HOST: usize = 0x2F0;
pub const INGAME_UI_ROOT_STRUCT: usize = 0x308;
pub const INGAME_GAMEPAD_UI_ROOT_STRUCT: usize = 0x318;
pub const INGAME_WORLD_DATA: usize = 0x328;

// UiRootStruct
pub const UI_ROOT_PTR: usize = 0xB8;

// AreaInstanceOffsets
pub const AREA_CURRENT_LEVEL: usize = 0x0CC;
pub const AREA_CURRENT_HASH: usize = 0x12C;
pub const AREA_ENVIRONMENTS_VEC: usize = 0x508;
pub const AREA_LOCAL_PLAYER_SERVER_DATA: usize = 0x5C8;
pub const AREA_LOCAL_PLAYER_PTR: usize = 0x5E8; // 0x5C8 + 0x20
pub const AREA_AWAKE_ENTITIES_MAP: usize = 0x750;
pub const AREA_SLEEPING_ENTITIES_MAP: usize = 0x760;
pub const AREA_TERRAIN_METADATA: usize = 0x940;

// TerrainStruct (relative to AREA_TERRAIN_METADATA)
pub const TERRAIN_TOTAL_TILES: usize = 0x18; // Vec2i64
pub const TERRAIN_TILE_DETAILS_VEC: usize = 0x28; // StdVector<TileStructure (0x38 bytes)>
pub const TERRAIN_GRID_WALKABLE_VEC: usize = 0xD0;
pub const TERRAIN_BYTES_PER_ROW: usize = 0x130; // i32
pub const TERRAIN_TILE_HEIGHT_MULT: usize = 0x134; // i16
pub const TERRAIN_STRUCT_SIZE: usize = 0x140;

// TileStructure (0x38 bytes)
pub const TILE_SIZE: usize = 0x38;
pub const TILE_SUBTILE_PTR: usize = 0x00;
pub const TILE_TGT_FILE_PTR: usize = 0x08;
pub const TILE_HEIGHT: usize = 0x30; // i16
pub const TILE_ID_X: usize = 0x34; // u8
pub const TILE_ID_Y: usize = 0x35; // u8
pub const TILE_ROTATION_SELECTOR: usize = 0x36; // u8
pub const TILE_TO_GRID: i32 = 23; // 0x17
pub const TILE_TO_WORLD: f32 = 250.0;
pub const TILE_HEIGHT_FINAL_MULT: f32 = 7.8125;

// WorldDataOffset
pub const WORLD_AREA_DETAILS_PTR: usize = 0x98;
pub const WORLD_TO_SCREEN_MATRIX: usize = 0x98 + 0xF8; // 0x190 (64 bytes, 16 f32)

// WorldAreaDetailsStruct & WorldAreaDatOffsets
pub const WORLD_AREA_DAT_ROW_PTR: usize = 0xA8;
pub const WORLD_AREA_DAT_ID_PTR: usize = 0x00;
pub const WORLD_AREA_DAT_NAME_PTR: usize = 0x08;
pub const WORLD_AREA_DAT_IS_TOWN: usize = 0x14;
pub const WORLD_AREA_DAT_HAS_WAYPOINT: usize = 0x15;

// EntityOffsets & ItemStruct
pub const ENTITY_DETAILS_PTR: usize = 0x08;
pub const ENTITY_COMPONENT_LIST_VEC: usize = 0x10;
pub const ENTITY_ID: usize = 0x88;
pub const ENTITY_IS_VALID: usize = 0x8C;

// EntityDetails
pub const ENTITY_DETAILS_NAME_WSTRING: usize = 0x08;
pub const ENTITY_DETAILS_LOOKUP_PTR: usize = 0x28;

// ComponentLookUpStruct
pub const COMP_LOOKUP_BUCKET: usize = 0x28; // StdBucket<ComponentNameAndIndexStruct (16 bytes)>

// Component Header
pub const COMP_OWNER_ENTITY_PTR: usize = 0x08;

// Render component
pub const RENDER_WORLD_POS: usize = 0x138; // Vec3f
pub const RENDER_MODEL_BOUNDS: usize = 0x144; // Vec3f
pub const RENDER_TERRAIN_HEIGHT: usize = 0x1B0; // f32

// Positioned component
pub const POSITIONED_REACTION: usize = 0x1E0; // u8; (reaction & 0x7F) == 1 => friendly

// Life component
pub const LIFE_HEALTH_OFFSET: usize = 0x1B0;
pub const LIFE_MANA_OFFSET: usize = 0x208;
pub const LIFE_ES_OFFSET: usize = 0x248;
pub const LIFE_WARD_OFFSET: usize = 0x338;
pub const VITAL_RESERVED_FLAT: usize = 0x10;
pub const VITAL_RESERVED_PCT: usize = 0x14;
pub const VITAL_REGEN: usize = 0x28;
pub const VITAL_TOTAL: usize = 0x2C;
pub const VITAL_CURRENT: usize = 0x30;
pub const LIFE_STRUCT_SIZE: usize = 0x330;

// Chest component
pub const CHEST_DATA_PTR: usize = 0x160;
pub const CHEST_IS_OPENED: usize = 0x168;
pub const CHEST_INTERNAL_STRONGBOX_PTR: usize = 0x50;

// Shrine component
pub const SHRINE_IS_USED: usize = 0x24;

// Targetable component
pub const TARGETABLE_IS_TARGETABLE: usize = 0x51;

// WorldItem & Base components
pub const WORLD_ITEM_ENTITY_PTR: usize = 0x28;
pub const BASE_DISPLAY_NAME_ROW_PTR: usize = 0x10;
pub const BASE_ITEM_TYPES_ROW_PTR: usize = 0x18;
pub const BASE_DISPLAY_NAME_OFFSET: usize = 0x30;

// MinimapIcon component
pub const MINIMAP_ICON_COMPLETE: usize = 0x10;
pub const MINIMAP_ICON_DAT_PTR: usize = 0x20;

// ObjectMagicProperties component
pub const OMP_RARITY: usize = 0xB0 + 0x94; // 0x144 (i32)

// Buffs component
pub const BUFFS_STATUS_EFFECTS_VEC: usize = 0x160;
pub const STATUS_EFFECT_BUFF_DEF_PTR: usize = 0x08;
pub const STATUS_EFFECT_TOTAL_TIME: usize = 0x18;
pub const STATUS_EFFECT_TIME_LEFT: usize = 0x1C;
pub const STATUS_EFFECT_SOURCE_ENTITY_ID: usize = 0x28;
pub const STATUS_EFFECT_RAW_STAGE: usize = 0x2C;
pub const STATUS_EFFECT_CHARGES: usize = 0x40;
pub const STATUS_EFFECT_FLASK_SLOT: usize = 0x42;
pub const STATUS_EFFECT_STRUCT_SIZE: usize = 0x50;

// BuffDefinitionsOffset
pub const BUFF_DEF_NAME_PTR: usize = 0x00;
pub const BUFF_DEF_TYPE: usize = 0x67;

// Stats component
pub const STATS_BY_ITEMS_PTR: usize = 0x160;
pub const STATS_BY_BUFFS_PTR: usize = 0x1C8;
pub const STATS_INTERNAL_VEC: usize = 0xF8;
pub const STAT_IS_HIDDEN_MONSTER: i32 = 871;
pub const STAT_IS_DEAD: i32 = 2423;

// Actor component (PoE2 1.0)
pub const ACTOR_ANIMATION_ID: usize = 0x8D0;
pub const ACTOR_ACTIVE_SKILLS_VEC: usize = 0xB28;
pub const ACTOR_COOLDOWNS_VEC: usize = 0xB40;
pub const ACTIVE_SKILL_STRUCT_SIZE: usize = 16;
pub const ACTIVE_SKILL_EQUIP_INFO: usize = 0x40;
pub const ACTIVE_SKILL_GRANTED_ROW_PTR: usize = 0x48;
pub const ACTIVE_SKILL_TOTAL_USES: usize = 0xE4;
pub const ACTIVE_SKILL_COOLDOWN_MS: usize = 0xE8;
pub const SKILL_CD_STRUCT_SIZE: usize = 0x50;
pub const SKILL_CD_DAT_ID: usize = 0x08;
pub const SKILL_CD_LIST_VEC: usize = 0x10;
pub const SKILL_CD_MAX_USES: usize = 0x30;
pub const SKILL_CD_TOTAL_MS: usize = 0x34;
pub const SKILL_CD_EQUIP_INFO: usize = 0x3C;

// Player component
pub const PLAYER_NAME_WSTRING: usize = 0x168; // fallback check in Player.cs if needed

// ServerData & Flasks
pub const SERVER_DATA_PLAYER_VEC: usize = 0x48;
pub const SERVER_DATA_INVENTORIES_VEC: usize = 0x320;
pub const INVENTORY_FLASK_ID: i32 = 12; // InventoryName.Flask1
pub const INVENTORY_TOTAL_BOXES: usize = 0x150;
pub const INVENTORY_ITEM_LIST_VEC: usize = 0x170;
pub const CHARGES_INTERNAL_PTR: usize = 0x10;
pub const CHARGES_CURRENT: usize = 0x18;
pub const CHARGES_PER_USE: usize = 0x18;

// ImportantUiElementsOffsets & UiElementBaseOffset (PoE2 1.0.0c)
pub const UI_LEFT_PANEL_PTR: usize = 0x710;
pub const UI_RIGHT_PANEL_PTR: usize = 0x718;
pub const UI_PASSIVE_TREE_PANEL_PTR: usize = 0x770;
pub const UI_ATLAS_SKILLS_PANEL_PTR: usize = 0x778;
pub const UI_WORLD_MAP_PANEL_PTR: usize = 0x7C8;
pub const UI_MAP_PARENT_PTR: usize = 0x808;
pub const UI_CONTROLLER_MAP_PARENT_PTR: usize = 0xB88;
pub const UI_ELEM_SELF: usize = 0x008;
pub const UI_ELEM_CHILDREN_VEC: usize = 0x010;
pub const UI_ELEM_PARENT_PTR: usize = 0x0B8;
pub const UI_ELEM_REL_POS: usize = 0x100;
pub const UI_ELEM_POS_MODIFIER: usize = 0x108;
pub const UI_ELEM_LOCAL_SCALE_MULT: usize = 0x118;
pub const UI_ELEM_FLAGS: usize = 0x168;
pub const UI_ELEM_SCALE_INDEX: usize = 0x172;
pub const UI_ELEM_UNSCALED_SIZE: usize = 0x270;
pub const UI_MAP_SHIFT: usize = 0x350;
pub const UI_MAP_DEFAULT_SHIFT: usize = 0x358;
pub const UI_MAP_ZOOM: usize = 0x394;
pub const UI_MAP_STRUCT_SIZE: usize = 0x3A0;

// AOB Patterns (from StaticOffsetsPatterns.cs, PoE2 1.0)
pub const PAT_GAME_STATES: &str =
    "48 39 2D ^ ?? ?? ?? ?? 0F 85 ?? ?? ?? ?? B9 ?? ?? ?? ?? E8 ?? ?? ?? ?? 48 8B F8 48 89 44 24 50";
pub const PAT_AREA_CHANGE_COUNTER: &str = "FF 05 ^ ?? ?? ?? ?? 49 8B 14 24 44 0F B6";
pub const PAT_TERRAIN_ROTATOR_HELPER: &str =
    "48 83 EC 38 41 0F B6 C0 4C 8B D1 4C 8B CA 48 8D 0D ?? ?? ?? ?? 44 0F B6 04 08 B8 08 00 00 00 8B 0A 44 3B C0 89 4C 24 24 BA 16 00 00 00 44 0F 47 C0 48 8D 05 ^ ?? ?? ?? ??";
pub const PAT_TERRAIN_ROTATION_SELECTOR: &str =
    "48 83 EC 38 41 0F B6 C0 4C 8B D1 4C 8B CA 48 8D 0D ^ ?? ?? ?? ??";
pub const PAT_GAME_CULL_SIZE: &str =
    "2B 0D ?? ?? ?? ?? 8B 05 ?? ?? ?? ?? 2B 05 ^ ?? ?? ?? ?? 0F 57 FF";
