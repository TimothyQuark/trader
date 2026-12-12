# Trader — Project Instructions

## Bevy development

- Prefer Bevy's built-in functionality when it fits. Use components for entity data, resources for shared game state, and systems and schedules to drive gameplay. Follow the project's existing plugin and system organization before introducing new abstractions or dependencies.
- Bevy is still pre-1.0, and releases can substantially rewrite APIs. Before using or changing a Bevy API, check the [latest official API docs](https://docs.rs/bevy/latest/bevy/) and verify the API against the version and features this project uses. Check `Cargo.toml` for the dependency and features and `Cargo.lock` for the resolved version. Use the [official migration guides](https://bevy.org/learn/migration-guides/) when comparing releases.
- Read the matching Bevy library source in Cargo's local cache or the corresponding upstream release tag to verify that an API behaves as intended and fits the use case. Official examples from that release can help; treat older tutorials, snippets, and examples as potentially outdated until you verify them against the version in use.

## Game design notes

These sections are for the maintainer's broad design explanations. Treat the prompts as space to fill in rather than as gameplay requirements.

### Game overview and player fantasy

Trader is a space roguelike about a lone trading ship exploring procedurally generated maps. The player can trade at planets and stations, fight pirates, and take wormholes to reach new maps.

<!-- Describe the intended player experience, tone, and long-term vision. -->

### Core gameplay loop

<!-- Describe what the player does from turn to turn, what decisions matter, and how a typical run unfolds. -->

### World and exploration

<!-- Describe the setting, map generation, points of interest, encounters, and travel between maps. -->

### Trade, combat, and progression

<!-- Describe how trading and combat relate to one another, and how the player's options change over a run. -->

### Design pillars and scope

<!-- Describe which qualities the game should prioritize, what belongs in the game, and what is out of scope. -->

### Coding style

Import statements should use the following order:
std
external libraries
super imports
crate imports

Avoid using magic numbers: instead use constants, either at the top of the file or in the function itself, which make it clear what a variable represents, e.g.
`const MIN_PLAYER_DISTANCE: u32 = 5;`
`const AMBUSH_DELAY_TICKS: RangeInclusive<u64> = 24..=40;`

The start if a system must be marked in the logger with a debug! entry, e.g.
`debug!("---------- Melee Combat running ----------");`

The start of a MapBuilder build method must be marked in a logger with an info! entry, e.g.
`info!("---------- Building new EmptySpaceBuilder map ----------");`

### Tools usage

Use OpenCode’s built-in `grep`, `read`, and `glob` tools for file inspection.
Use `grep` to locate matches, `read` for surrounding lines, and `glob` to
find paths. Use shell `grep` or `git grep` only when the built-in tools
cannot provide the needed behavior. Keep those shell calls separate.