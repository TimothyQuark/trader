# Asset Development Manual

## Font & Character sets usage

TODO

## Catalog data

The game loads all catalogs from TOML. Run `cargo test --locked shipped_` to validate the shipped data and its references.

To inspect spawn odds from the same data the game uses, run `python3 scripts/spawn_probabilities.py empty_space 5` from the repository root. The helper requires Python 3.11 or newer and SciPy.

[`factions.toml`](factions.toml) defines faction IDs and directional relationships. [`ship_chassis.toml`](ship_chassis.toml) defines reusable chassis. [`spawn_ships.toml`](spawn_ships.toml) defines ship templates, and [`spawn_tables.toml`](spawn_tables.toml) defines the encounter tables that reference them. [`items.toml`](items.toml) defines the item catalog.

### Items (`items.toml` → `items`)

| Field | Type | Meaning |
| --- | --- | --- |
| `id` | String | Unique stable item ID, for example `"item_repair_kit"`. The starting loadout requires this ID. |
| `singular_name` | String | Name for one unit, for example `"Repair Kit"`. |
| `plural_name` | String | Name for multiple units, for example `"Repair Kits"`. |
| `glyph` | String | Single character supported by the game's CP437 tileset, for example `"+"` for a repair kit. |
| `unit_weight` | Nonnegative integer | Weight per unit. |
| `base_credits` | Nonnegative integer | Base value in credits per unit. |

Inventories store item IDs and quantities. The catalog supplies their names, weights, and prices. Startup checks that every spawn cargo reference exists in the catalog.

### Chassis (`ship_chassis.toml` → `chassis`)

| Field | Type | Meaning |
| --- | --- | --- |
| `id` | String | Unique chassis ID, for example `"chassis_pirate_small"`. The player starts with `"chassis_init_player"`, which must be present. |
| `cargo_capacity` | Nonnegative integer | Maximum weight the hold can accept when transferring visible cargo. Hidden cargo does not count toward this limit. |
| `stats` | Record | Base ship stats. A newly spawned ship starts with full health and shields. |

#### Chassis stats (`stats`)

All fields are required. Values are integers.

| Field | Meaning |
| --- | --- |
| `starting_fuel` | Fuel given to the ship at spawn. |
| `speed` | Movement cost in game ticks. Lower is faster. |
| `max_health` | Maximum and starting health. Must be positive. |
| `health_regen` | Delay in game ticks set after recovering one point of health. Applies to ships with a health regeneration timer. |
| `armor` | Flat amount subtracted from incoming melee damage, down to a minimum of zero damage. |
| `max_shields` | Maximum and starting shield points. `0` means no shields. |
| `shield_regen` | Shield recharge timing stat in ticks. Shield recharge isn't implemented yet. |
| `melee_speed` | Attack cost in game ticks for the close-range weapon. Lower is faster. |
| `melee_dmg` | Close-range damage before the target's armor is applied. |
| `ranged_speed` | Ranged attack timing stat in ticks. Ranged attacks aren't implemented yet. |
| `ranged_dmg` | Base damage stat for ranged attacks. |

### Ships (`spawn_ships.toml` → `ships`)

These ships use the existing pirate AI. Several ship definitions can share a chassis.

| Field | Required? | Meaning |
| --- | --- | --- |
| `id` | Yes | Unique ship ID. A spawn entry refers to it with `target = { kind = "ship", id = "your_ship_id" }`. |
| `name` | Yes | Display name. Different ships can share a name. |
| `glyph` | Yes | One-character string supported by the game's CP437 tileset, for example `"P"`. |
| `fg` | No | Glyph foreground color as a hex string, for example `"#FF0000"`. Defaults to red. Background and render order are set in Rust. |
| `chassis` | Yes | ID from `ship_chassis.toml`, which supplies stats and cargo capacity. |
| `faction` | Yes | ID from `factions.toml`. |
| `ai` | No | AI behavior, for example `"PursueHostiles"`. Defaults to `"Passive"`. |
| `visible_stacks` | No | Fixed starting cargo in the ship's visible inventory. Defaults to `[]`. |
| `hidden_stacks` | No | Guaranteed drops on destruction. These items stay out of the visible inventory. Defaults to `[]`. |
| `cargo_rolls` | No | Independent rolls that add random visible cargo at spawn. Defaults to `[]`. |

#### Item stacks (`visible_stacks`, `hidden_stacks`)

| Field | Meaning |
| --- | --- |
| `item` | Quoted ID from `items.toml`, for example `"item_repair_kit"`. |
| `quantity` | Nonnegative number of units. `0` adds nothing. For example, `{ item = "item_repair_kit", quantity = 1 }` adds one repair kit. |

#### Cargo rolls (`cargo_rolls`)

| Field | Meaning |
| --- | --- |
| `item` | Quoted item ID, using the same values as item stacks. |
| `chance` | Probability this roll succeeds, from `0.0` to `1.0`. For example, `0.40` means 40%. |
| `min_quantity` | Nonnegative minimum quantity on success, inclusive. |
| `max_quantity` | Maximum quantity on success, inclusive. Must be at least `min_quantity`. |

### Spawn tables (`spawn_tables.toml` → `tables`)

| Field | Meaning |
| --- | --- |
| `id` | Unique table ID. The Empty Space builder uses `"empty_space"`, which must be present. |
| `attempts` | Record controlling how many times the room rolls on this table. |
| `entries` | List of weighted outcomes. At least one entry must have a positive base `weight`. |

#### Spawn attempts (`attempts`)

The game rolls an integer from `min` through `max`, adds `offset` and `per_depth × (depth − 1)`, then clamps the result to a minimum of zero. It caps the result at `max_rolls` if set and at the number of eligible tiles.

| Field | Required? | Meaning |
| --- | --- | --- |
| `min` | Yes | Lowest base roll count, inclusive. Must be nonnegative and no greater than `max`. |
| `max` | Yes | Highest base roll count, inclusive, before depth scaling and caps. |
| `offset` | Yes | Flat adjustment, which can be negative. |
| `per_depth` | Yes | Nonnegative number of extra rolls per level after depth 1. |
| `max_rolls` | No | Absolute ceiling after depth scaling. Empty Space sets it to `10`. `0` disables spawning; omission adds no ceiling beyond the eligible-tile limit. |

#### Spawn entries (`entries`)

| Field | Required? | Meaning |
| --- | --- | --- |
| `target` | Yes | `{ kind = "ship", id = "ship_id" }` spawns a defined ship, `{ kind = "debris" }` spawns empty debris, and `{ kind = "nothing" }` consumes the roll without spawning an entity. |
| `weight` | Yes | Nonnegative relative weight at depth 1. An entry with an effective weight of `0` cannot be selected. |
| `weight_per_depth` | No | Extra weight per level after depth 1. Defaults to `0`. |
