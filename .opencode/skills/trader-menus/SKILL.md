---
name: trader-menus
description: Use when creating, refactoring, or debugging a menu in Trader, including gameplay overlays, standalone settings screens, keyboard-driven tables, and issues with menu state, input, or cleanup.
---

# Trader menus

## Establish the screen’s behavior

Identify where the screen opens, what stays visible, which systems keep running, and where Cancel and Confirm lead, as well as entering and leaving the menu.

E.g. A cargo overlay leaves the map visible while navigation is free; a settings screen opened from two places may need to return to either caller. Ask about ambiguous behavior that affects gameplay.

For a refactor, trace existing entry points, bindings, game turn costs, and exits first; preserve them unless the request changes them.

## Choose the closest working example

Paths below are relative to the repository root. Read the current implementation rather than copying an old Bevy snippet. Follow `AGENTS.md` for checking APIs against the project's resolved Bevy version.

- `src/systems/inventory.rs`: inspect `setup_inventory_menu`, `spawn_cargo_table`, `inventory_menu_input`, and the tests in the same file for a multi-column overlay with several actions.
- `src/systems/main_menu.rs`: inspect the standalone screen, its buttons, and cleanup.
- `src/main.rs`: trace `AppState` registration, entry systems, and input run conditions. Check `src/systems/input.rs` for gameplay bindings and `src/systems/hover_tooltip.rs` for map interactions that might remain visible.

## Reuse the view where the behavior overlaps

Build the root and its layout on entry, update the affected labels or rows while open, and remove the root and discard the draft on exit. Follow the relevant menu's existing cleanup mechanism. In Trader, `InventoryMenu` and `DropCargo` share `setup_inventory_menu`: the layout can be the same even when the source rows, controls, or confirmation behavior differ. Use `AppState` for differences that affect scheduling or return paths; keep the highlighted row, target entity, and draft quantities in menu-local data. Share existing builders when they fit rather than introducing a framework for a single screen.

For table menus, give the **header** a title, context, and useful totals. Use the same column definitions for headings and rows so quantities align. Distinguish the highlighted row from quantities selected across rows. Keep ordering stable, handle empty lists without indexing row zero, and keep the active row visible in long lists. Use the **footer** for the current mode's keys, feedback, and consequences such as projected cost. For a simple choice screen, use the button layout instead.

Be careful designing a menu that makes direct use of the Terminal: this is a special visual layer that uses Sprites and not fonts directly, so ask the user for clarification. Most menus are overlays that use Bevy functionality, not the features in `terminal.rs`.

## Handle input and game effects separately

Only the active screen should consume its controls. Check shared bindings (for example `>` and the gameplay period/wait key), held Confirm, and the frame that opens or closes the menu. For overlays, check already-visible map tooltips as well as future hover input.

For a transaction, edit a draft until Confirm. Recheck the target, quantities, and applicable limits against current game data before applying the whole change once. On failure, explain what the player can revise; on Cancel, discard the draft. Charge time and choose the return state according to the action that actually succeeded. A read-only view needs no transaction, and a setting designed to apply immediately needs no fictitious confirmation step.

## Verify through the normal entry points

Write focused tests for the changed behavior. For a refactor, use existing tests or add a regression case before moving shared code. Follow the headless `App` and key-tap helpers in `src/systems/inventory.rs` to exercise opening, interacting, and leaving through the real schedules. Select cases that distinguish the modes:

- Open from each supported caller, then cancel and reopen. Assert the destination state, cleanup of old UI and selections, and whether game time advanced.
- For a table, exercise an empty list and row boundaries. For a transaction, verify cancellation, a rejected confirmation, and an exact successful change including any turn cost. Test a shared layout from both modes to catch controls leaking across them.
- Run the relevant Rust tests. In a playthrough, check column alignment, readable highlights and footer, overlay visibility, and that menu keys don't move the ship. Report separately what was tested automatically and what still needs visual verification.
