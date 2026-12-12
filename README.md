# Trader Space Game

A small hobby roguelike made using the [Bevy](https://github.com/bevyengine/bevy) game engine. Takes inspiration from the [Roguelike Tutorial](https://github.com/amethyst/rustrogueliketutorial), but self implemented and continues to diverge from the original.

Play as a lonely trading ship in the endless expanse of deep space. Each map contains randomly generated ships, planets and other interactive elements. Fight pirates, visit planets and space stations to trade, and much more. Use the wormhole to travel to the next map, see how far you can make it!

This game is currently a work in progress. There is no explicit objective, and features are still very barebones.

## Installation

Currently, the game is compiled for the latest versions of MacOS, Windows, and Ubuntu using Github Actions. The game is tested with Windows and Ubuntu, so these are the only platforms I can make explicit promises for.

To play the game, head to the [releases](https://github.com/TimothyQuark/trader/releases) page, and download the relevant executable for your platform. You will also need to download and unzip the assets folder next to the executable, as it contains important files to play the game.

## Controls

### Main Menu

| Input | Action |
| --- | --- |
| Click or tap **New Game** | Start a new game. |
| Click or tap **Quit** | Exit the game. |

### Map

Moving toward an adjacent ship attacks it instead of moving. This works in all eight directions.

| Input | Action |
| --- | --- |
| `↑`, `↓`, `←`, `→` | Move one tile in given direction. |
| Hold `Left Shift` and press `←` or `→` | Move diagonally up-left or up-right. |
| Hold `Left Ctrl` and press `←` or `→` | Move diagonally down-left or down-right. |
| `.` | Wait one turn without moving. |
| `E` | Enter the wormhole on your tile to travel to the next map. |
| `I` | Open **Ship Cargo**. |
| `G` | Open **Debris Pickup** on ordinary debris. On a wreck, the first press spends three ticks searching; press again to pick up any salvage. |
| Hover over a tile | Highlight the tile and show information about its terrain or occupants when available. |
| Left-click an occupied tile | Cycle the tooltip through its occupants and terrain. |

### Ship Cargo

| Input | Action |
| --- | --- |
| `D` | Open **Drop Cargo** to choose items to discard. |
| `Esc` | Return to the map. |

### Debris Pickup

| Input | Action |
| --- | --- |
| `↑` / `↓` | Select the previous or next item. |
| `<` / `>` | Decrease or increase the pickup quantity for the selected item by one. |
| `Enter` | Pick up the selected cargo and return to the map if it fits. Each unit picked up costs one tick. |
| `Esc` | Return to the map without picking anything up. |

### Drop Cargo

| Input | Action |
| --- | --- |
| `↑` / `↓` | Select the previous or next item. |
| `<` / `>` | Decrease or increase the discard quantity for the selected item by one. |
| `Enter` | Permanently discard the selected cargo and return to **Ship Cargo**. |
| `Esc` | Return to **Ship Cargo** without discarding anything. |

## Testing a specific map

Run `TRADER_NEXT_MAP=graveyard cargo run` to make every level from depth 2 onward a ship graveyard. Use `empty_space` to force regular star systems instead. Depth 1 is always a regular star system.

## Logs

This game saves log files in the standard locations for debugging purposes.

Each launch writes a `trader-*.log` and an `engine-*.log` with the same run ID. The engine log includes system and renderer information. Older logs are kept until you delete them.

| Platform | Log folder |
| --- | --- |
| Windows | `%LOCALAPPDATA%\Space Trader\data\logs` |
| macOS | `~/Library/Application Support/Space-Trader/logs` |
| Linux | `$XDG_DATA_HOME/spacetrader/logs` when set to an absolute path; otherwise `~/.local/share/spacetrader/logs` |

If you're reporting an issue, include both files from the affected launch. Trader logs at `INFO` and the engine at `WARN` by default. To get more detail, set the `RUST_LOG` environment variable before launching, for example to `trader=debug` or `trader=debug,bevy_render=debug`.

## License

Trader’s original code is [MIT-licensed](LICENSE). See [Third-party notices](THIRD_PARTY_NOTICES.md) for the font and bitmap atlas licenses and upstream code credits.
