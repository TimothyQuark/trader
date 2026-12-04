# Trader Space Game

A small hobby roguelike made using the [Bevy](https://github.com/bevyengine/bevy) game engine. Takes inspiration from the [Roguelike Tutorial](https://github.com/amethyst/rustrogueliketutorial), but self implemented and continues to diverge from the original.

Play as a lonely trading ship in the endless expanse of deep space. Each map contains randomly generated ships, planets and other interactive elements. Fight pirates, visit planets and space stations to trade, and much more. Use the wormhole to travel to the next map, see how far you can make it!

This game is currently a work in progress. There is no explicit objective, and features are still very barebones.

## Installation

Currently, the game is compiled for the latest versions of MacOS, Windows, and Ubuntu using Github Actions. The game is tested with Windows and Ubuntu, so these are the only platforms I can make explicit promises for.

To play the game, head to the [releases](https://github.com/TimothyQuark/trader/releases) page, and download the relevant executable for your platform. You will also need to download and unzip the assets folder next to the executable, as it contains important files to play the game.

## Controls

* Use the `arrows keys` to move your spaceship. Use CMD and SHIFT with the arrow keys to move diagonally.
* Use the `arrow keys` to attack enemies in close range.
* Enter or examine a location under the Player using the `E` key.
* Use the `.` key to wait for a turn.

## Logs

This game saves log files in the standard locations for debugging purposes.

Each launch writes a `trader-*.log` and an `engine-*.log` with the same run ID. The engine log includes system and renderer information. Older logs are kept until you delete them.

| Platform | Log folder |
| --- | --- |
| Windows | `%LOCALAPPDATA%\Space Trader\data\logs` |
| macOS | `~/Library/Application Support/Space-Trader/logs` |
| Linux | `$XDG_DATA_HOME/spacetrader/logs` when set to an absolute path; otherwise `~/.local/share/spacetrader/logs` |

If you're reporting an issue, include both files from the affected launch. Trader logs at `INFO` and the engine at `WARN` by default. To get more detail, set the `RUST_LOG` environment variable before launching, for example to `trader=debug` or `trader=debug,bevy_render=debug`.