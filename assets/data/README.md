# Asset Development Manual

## Font & Character sets usage

TODO

## Ship and spawn data

Files: `ship_chassis.ron` and `spawn_tables.ron`

Edit [`assets/data/ship_chassis.ron`](assets/data/ship_chassis.ron) to change a chassis's stats and cargo capacity. In [`assets/data/spawn_tables.ron`](assets/data/spawn_tables.ron), define a ship with a unique ID, display name, glyph, and chassis ID, then reference it as `Ship("your_ship_id")` in a room's table. These ships use the existing pirate AI.

Ship definitions accept optional `visible_stacks`, `hidden_stacks`, and `cargo_rolls` lists. Visible stacks are fixed starting cargo; hidden stacks stay out of the cargo hold and are guaranteed drops. Each `cargo_rolls` entry independently adds visible cargo with a probability from `0.0` to `1.0` and an inclusive quantity range, for example `(kind: Spices, chance: 0.40, min_quantity: 1, max_quantity: 3)`. An omitted list or `[]` adds no items.

Empty Space uses the `empty_space` table. The other entry types are `Debris` and `Nothing`. Weights are relative; `0` disables an entry at the first depth, and `weight_per_depth` adds weight at each subsequent depth. Relaunch the game to apply changes, or run `cargo test shipped_spawn_tables` to validate the references without opening the game.

Set `max_rolls` inside a table's `attempts` to cap the total rolls per room after depth scaling. Empty Space caps rolls at `10`. Use `0` to disable spawning, or omit `max_rolls` to leave the table limited only by available tiles.
