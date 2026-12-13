//! Cargo overlays for inspecting the hold, picking up debris, and discarding items.

use std::collections::HashMap;

use bevy::{input::keyboard::Key, prelude::*};

use super::{terminal::GameLog, time::GameTime};
use crate::{
    catalog::item_catalog::{ItemCatalog, ItemId},
    components::{
        inventory::{Debris, Inventory, ItemStack, TransferError, WreckSearchState},
        map::Position,
        rendering::MouseTooltip,
        ships::Player,
        timers::WaitTimer,
    },
    spawner::{debris_appearance, wreck_appearance},
    text::default_textstyle,
    AppState,
};

const TABLE_FONT_SIZE: f32 = 16.0;
// Ac437 IBM BIOS advances each character by 666 of its 800 units per em.
const CHAR_WIDTH: f32 = TABLE_FONT_SIZE * 666.0 / 800.0;
const ACCENT: Color = Color::srgb(0.68, 0.80, 0.90);
const HIGHLIGHT: Color = Color::srgb(1.0, 0.82, 0.35);
const PICKUP_TICKS_PER_UNIT: u64 = 1;
const SELECTION_HINTS: &str = "Up/Down: Row   < >: Qty   Esc: Cancel   Enter: Confirm";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CargoAction {
    Pickup(Entity),
    Drop,
}

/// Selection state for a pickup or discard, kept separate from live cargo until confirmation.
#[derive(Component)]
pub struct CargoDraft {
    action: CargoAction,
    rows: Vec<ItemStack>,
    highlighted: usize,
    selected: HashMap<ItemId, u32>,
    feedback: String,
}

impl CargoDraft {
    /// Starts an empty selection for the target debris pile's available cargo.
    pub fn pickup(target: Entity, stock: &Inventory, items: &ItemCatalog) -> Self {
        Self::new(CargoAction::Pickup(target), stock, items)
    }

    fn new(action: CargoAction, stock: &Inventory, items: &ItemCatalog) -> Self {
        let mut rows = stock.stacks().to_vec();
        rows.sort_by_key(|stack| items.definition(stack.item.as_str()).name_for(1));
        let selected = rows.iter().map(|stack| (stack.item.clone(), 0)).collect();
        Self {
            action,
            rows,
            highlighted: 0,
            selected,
            feedback: String::new(),
        }
    }

    /// Shows the projected hold weight and the consequence of confirming the selection.
    fn summary(&self, cargo: &Inventory, items: &ItemCatalog) -> String {
        let (projected_weight, detail) = match self.action {
            CargoAction::Pickup(_) => {
                let units: u64 = self.selected.values().map(|&qty| u64::from(qty)).sum();
                (
                    cargo
                        .used_weight(items)
                        .saturating_add(Inventory::selection_weight(&self.selected, items)),
                    format!("Pickup time: {} ticks", units * PICKUP_TICKS_PER_UNIT),
                )
            }
            CargoAction::Drop => {
                let remaining_weight = cargo
                    .stacks()
                    .iter()
                    .map(|stack| {
                        let selected = self.selected.get(&stack.item).copied().unwrap_or(0);
                        let remaining = stack.quantity.saturating_sub(selected);
                        items.definition(stack.item.as_str()).weight_for(remaining)
                    })
                    .fold(0, u64::saturating_add);
                (remaining_weight, "Dropped items are lost.".to_owned())
            }
        };
        format!(
            "Projected Storage: {projected_weight} / {}\n{detail}",
            cargo.capacity
        )
    }

    fn show_error(&mut self, error: TransferError, stock: &Inventory, items: &ItemCatalog) {
        self.feedback = match error {
            TransferError::CapacityExceeded {
                projected_weight,
                capacity,
            } => format!("Not enough storage: {projected_weight} / {capacity}."),
            TransferError::InsufficientStock {
                item,
                requested,
                available,
            } => {
                for row in &mut self.rows {
                    row.quantity = stock.quantity(row.item.as_str());
                }
                format!(
                    "{}: selected {requested}, only {available} available.",
                    items.definition(item.as_str()).name_for(1)
                )
            }
            TransferError::QuantityOverflow { item } => {
                format!(
                    "Too many {} to fit in one stack.",
                    items.definition(item.as_str()).plural_name
                )
            }
        };
    }
}

#[derive(Component)]
pub(crate) enum CargoLabel {
    Summary,
    Feedback,
    Cell { row: usize, value: ColumnValue },
}

#[derive(Clone, Copy)]
pub(crate) enum ColumnValue {
    Stack(fn(&ItemStack, &ItemCatalog) -> String),
    Selected,
}

#[derive(Clone, Copy)]
struct CargoColumn {
    heading: &'static str,
    fixed_chars: Option<u16>,
    value: ColumnValue,
}

const ITEM_COLUMN: CargoColumn = CargoColumn {
    heading: "Item",
    fixed_chars: None,
    value: ColumnValue::Stack(|stack, items| {
        items
            .definition(stack.item.as_str())
            .name_for(stack.quantity)
            .to_owned()
    }),
};

const CARGO_COLUMNS: &[CargoColumn] = &[
    ITEM_COLUMN,
    CargoColumn {
        heading: "Qty.",
        fixed_chars: Some(6),
        value: ColumnValue::Stack(|stack, _| stack.quantity.to_string()),
    },
    CargoColumn {
        heading: "Total ☼",
        fixed_chars: None,
        value: ColumnValue::Stack(|stack, items| {
            items
                .definition(stack.item.as_str())
                .base_value_for(stack.quantity)
                .to_string()
        }),
    },
    CargoColumn {
        heading: "Total Weight",
        fixed_chars: None,
        value: ColumnValue::Stack(|stack, items| stack.total_weight(items).to_string()),
    },
    CargoColumn {
        heading: "☼",
        fixed_chars: None,
        value: ColumnValue::Stack(|stack, items| {
            items
                .definition(stack.item.as_str())
                .base_credits
                .to_string()
        }),
    },
    CargoColumn {
        heading: "Weight",
        fixed_chars: None,
        value: ColumnValue::Stack(|stack, items| {
            items
                .definition(stack.item.as_str())
                .unit_weight
                .to_string()
        }),
    },
];

const SELECTION_COLUMNS: &[CargoColumn] = &[
    ITEM_COLUMN,
    CargoColumn {
        heading: "Available",
        fixed_chars: None,
        value: ColumnValue::Stack(|stack, _| stack.quantity.to_string()),
    },
    CargoColumn {
        heading: "Selected",
        fixed_chars: None,
        value: ColumnValue::Selected,
    },
];

/// Builds the shared overlay using either the player's hold or the active selection draft.
pub fn setup_inventory_menu(
    mut commands: Commands,
    assets: Res<AssetServer>,
    items: Res<ItemCatalog>,
    cargo: Single<&Inventory, With<Player>>,
    drafts: Query<&CargoDraft>,
    state: Res<State<AppState>>,
) {
    // Hover updates pause in this state, so clear the tooltip from the last map frame.
    commands.despawn_all::<With<MouseTooltip>>();
    let font = default_textstyle(&assets)
        .with_font_size(TABLE_FONT_SIZE)
        .with_font_smoothing(FontSmoothing::None);
    let draft = drafts.single().ok();
    let (title, columns, rows, empty_message, hints) = match draft {
        Some(draft) => (
            match draft.action {
                CargoAction::Pickup(_) => "Debris Pickup",
                CargoAction::Drop => "Drop Cargo",
            },
            SELECTION_COLUMNS,
            draft.rows.as_slice(),
            "No items",
            SELECTION_HINTS,
        ),
        None => (
            "Ship Cargo",
            CARGO_COLUMNS,
            cargo.stacks(),
            "Your cargo hold is empty.",
            "D: Drop cargo   Esc: Close",
        ),
    };

    commands
        .spawn((
            DespawnOnExit(*state.get()),
            Node {
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                align_items: AlignItems::Center,
                justify_content: JustifyContent::Center,
                ..default()
            },
            BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.35)),
        ))
        .with_children(|overlay| {
            overlay
                .spawn((
                    Node {
                        width: Val::Percent(80.0),
                        height: Val::Percent(80.0),
                        flex_direction: FlexDirection::Column,
                        row_gap: Val::Px(16.0),
                        ..default()
                    },
                    BackgroundColor(Color::srgb(0.12, 0.14, 0.18)),
                ))
                .with_children(|panel| {
                    panel
                        .spawn((
                            Node {
                                padding: UiRect::axes(Val::Px(16.0), Val::Px(12.0)),
                                align_items: AlignItems::Center,
                                justify_content: JustifyContent::SpaceBetween,
                                ..default()
                            },
                            BackgroundColor(Color::srgb(0.18, 0.24, 0.32)),
                        ))
                        .with_children(|bar| {
                            bar.spawn((Text::new(title), font.clone().with_font_size(24.0)));
                            if let Some(draft) = draft {
                                bar.spawn((
                                    Text::new(draft.summary(&cargo, &items)),
                                    font.clone(),
                                    CargoLabel::Summary,
                                ));
                            } else {
                                bar.spawn((
                                    Text::new(format!(
                                        "☼{}   Storage Capacity: {} / {}",
                                        cargo.credits,
                                        cargo.used_weight(&items),
                                        cargo.capacity
                                    )),
                                    font.clone(),
                                ));
                            }
                        });
                    spawn_cargo_table(
                        panel,
                        &font,
                        columns,
                        rows,
                        empty_message,
                        draft.is_some(),
                        &items,
                    );
                    if draft.is_some() {
                        panel.spawn((
                            Text::new(""),
                            font.clone(),
                            TextColor(HIGHLIGHT),
                            CargoLabel::Feedback,
                        ));
                    }
                    panel.spawn((
                        Node {
                            margin: UiRect::top(Val::Auto),
                            padding: UiRect::axes(Val::Px(16.0), Val::Px(12.0)),
                            ..default()
                        },
                        Text::new(hints),
                        font,
                        TextColor(ACCENT),
                    ));
                });
        });
}

/// Lays out the headings, item rows, and empty-state message on a shared grid.
fn spawn_cargo_table(
    panel: &mut ChildSpawnerCommands,
    font: &TextFont,
    columns: &[CargoColumn],
    rows: &[ItemStack],
    empty_message: &str,
    selectable: bool,
    items: &ItemCatalog,
) {
    let mut tracks = vec![GridTrack::max_content()]; // Leading pipe
    for column in columns {
        tracks.push(match column.fixed_chars {
            Some(chars) => GridTrack::px(f32::from(chars) * CHAR_WIDTH),
            None => GridTrack::auto(),
        });
        tracks.push(GridTrack::max_content()); // Pipe after this column
    }
    panel
        .spawn(Node {
            display: Display::Grid,
            grid_template_columns: tracks,
            justify_content: JustifyContent::Stretch,
            align_items: AlignItems::Center,
            margin: UiRect::horizontal(Val::Px(12.0)),
            column_gap: Val::Px(2.0),
            row_gap: Val::Px(8.0),
            ..default()
        })
        .with_children(|table| {
            spawn_cargo_row(table, font, columns, None, None, items);
            table.spawn((
                Node {
                    grid_column: GridPlacement::start_end(1, -1),
                    height: Val::Px(1.0),
                    ..default()
                },
                BackgroundColor(ACCENT),
            ));
            for (index, stack) in rows.iter().enumerate() {
                spawn_cargo_row(
                    table,
                    font,
                    columns,
                    Some(stack),
                    selectable.then_some(index),
                    items,
                );
            }
            if rows.is_empty() {
                table.spawn((
                    Node {
                        grid_column: GridPlacement::start_end(1, -1),
                        ..default()
                    },
                    Text::new(empty_message),
                    font.clone(),
                ));
            }
        });
}

fn spawn_cargo_row(
    table: &mut ChildSpawnerCommands,
    font: &TextFont,
    columns: &[CargoColumn],
    stack: Option<&ItemStack>,
    selection_row: Option<usize>,
    items: &ItemCatalog,
) {
    let pipe = || (Text::new("|"), font.clone(), TextColor(ACCENT));
    table.spawn(pipe());
    for column in columns {
        let (text, color, layout) = match stack {
            Some(stack) => {
                let value = match column.value {
                    ColumnValue::Stack(value) => value(stack, items),
                    ColumnValue::Selected => "0".to_owned(),
                };
                (value, Color::WHITE, TextLayout::no_wrap())
            }
            None => (column.heading.to_owned(), ACCENT, TextLayout::default()),
        };
        let mut cell_font = font.clone();
        if let Some(width) = column.fixed_chars {
            let chars = text.chars().count();
            if chars > usize::from(width) {
                cell_font =
                    cell_font.with_font_size(TABLE_FONT_SIZE * f32::from(width) / chars as f32);
            }
        }
        let mut cell = table.spawn((Text::new(text), layout, cell_font, TextColor(color)));
        if let Some(index) = selection_row {
            cell.insert(CargoLabel::Cell {
                row: index,
                value: column.value,
            });
        }
        table.spawn(pipe());
    }
}

/// Handles navigation, cancellation, and confirmation against live cargo.
/// A successful nonempty pickup advances the turn; discarding returns to the cargo view.
pub fn inventory_menu_input(
    mut commands: Commands,
    keys: Res<ButtonInput<KeyCode>>,
    characters: Res<ButtonInput<Key>>,
    items: Res<ItemCatalog>,
    mut drafts: Query<&mut CargoDraft>,
    mut wrecks: Query<
        (&Position, &mut Inventory, Option<&WreckSearchState>),
        (With<Debris>, Without<Player>),
    >,
    mut player: Single<(&Position, &mut Inventory, &mut WaitTimer), With<Player>>,
    time: Res<GameTime>,
    mut log: ResMut<GameLog>,
    state: Res<State<AppState>>,
    mut next_state: ResMut<NextState<AppState>>,
) {
    if keys.just_pressed(KeyCode::Escape) {
        next_state.set(if *state.get() == AppState::DropCargo {
            AppState::InventoryMenu
        } else {
            AppState::AwaitingInput
        });
        return;
    }
    let (player_position, cargo, wait) = &mut *player;
    let Ok(mut draft) = drafts.single_mut() else {
        if keys.just_pressed(KeyCode::KeyD) && *state.get() == AppState::InventoryMenu {
            commands.spawn((
                CargoDraft::new(CargoAction::Drop, cargo, &items),
                DespawnOnExit(AppState::DropCargo),
            ));
            next_state.set(AppState::DropCargo);
        }
        return;
    };

    let confirm = keys.just_pressed(KeyCode::Enter);
    match draft.action {
        CargoAction::Pickup(target) => {
            let Ok((wreck_position, mut stock, search)) = wrecks.get_mut(target) else {
                next_state.set(AppState::AwaitingInput);
                return;
            };
            if wreck_position != *player_position
                || matches!(
                    search,
                    Some(WreckSearchState::Unsearched | WreckSearchState::Searching)
                )
            {
                next_state.set(AppState::AwaitingInput);
                return;
            }
            if confirm {
                info!("Attempting to pickup {:?}", &draft.selected);

                match stock.transfer_to(cargo, &draft.selected, &items) {
                    Ok(0) => {
                        info!("Picked up {:?}", &draft.selected);
                        next_state.set(AppState::AwaitingInput);
                    }
                    Ok(units) => {
                        let mut picked_up = draft.selected.iter().filter(|&(_, &qty)| qty > 0);
                        let message = match (picked_up.next(), picked_up.next()) {
                            (Some((item, &qty)), None) => {
                                let name = items.definition(item.as_str()).name_for(qty);
                                format!("You have picked up {qty}x {name}")
                            }
                            _ => "You have picked up items".to_owned(),
                        };
                        log.new_log(message, time.tick);

                        if stock.stacks().is_empty() {
                            info!("Picked up {:?}", &draft.selected);

                            let appearance = if search.is_some() {
                                wreck_appearance(true)
                            } else {
                                debris_appearance(true)
                            };
                            commands.entity(target).insert(appearance);
                        }
                        wait.turns += units * PICKUP_TICKS_PER_UNIT;
                        next_state.set(AppState::RunAI);
                    }
                    Err(error) => {
                        warn!("Failed to pickup {:?} because {:?}", &draft.selected, error);
                        draft.show_error(error, &stock, &items);
                    }
                }
            }
        }
        CargoAction::Drop => {
            if confirm {
                info!("Attempting to drop {:?}", &draft.selected);

                match cargo.discard(&draft.selected) {
                    Ok(()) => {
                        info!("Discarded {:?}", &draft.selected);
                        next_state.set(AppState::InventoryMenu);
                    }
                    Err(error) => {
                        warn!(
                            "Failed to discard {:?} because {:?}",
                            &draft.selected, error
                        );
                        draft.show_error(error, cargo, &items);
                    }
                }
            }
        }
    }
    if confirm {
        return;
    }
    let draft = &mut *draft;
    let Some(stack) = draft.rows.get(draft.highlighted) else {
        return;
    };
    if keys.just_pressed(KeyCode::ArrowUp) {
        draft.highlighted = draft.highlighted.saturating_sub(1);
    } else if keys.just_pressed(KeyCode::ArrowDown) {
        draft.highlighted = (draft.highlighted + 1).min(draft.rows.len() - 1);
    } else if characters.just_pressed(Key::Character("<".into())) {
        draft.feedback.clear();
        let qty = draft.selected.get_mut(&stack.item).unwrap();
        *qty = qty.saturating_sub(1);
    } else if characters.just_pressed(Key::Character(">".into())) {
        draft.feedback.clear();
        let qty = draft.selected.get_mut(&stack.item).unwrap();
        if *qty < stack.quantity {
            *qty += 1;
        }
    }
}

/// Refreshes the highlights, quantities, and feedback when a selection changes.
pub fn refresh_cargo_labels(
    items: Res<ItemCatalog>,
    drafts: Query<&CargoDraft, Changed<CargoDraft>>,
    cargo: Single<&Inventory, With<Player>>,
    mut labels: Query<(&CargoLabel, &mut Text, &mut TextColor)>,
) {
    let Ok(draft) = drafts.single() else { return };
    for (label, mut text, mut color) in &mut labels {
        match *label {
            CargoLabel::Summary => text.0 = draft.summary(&cargo, &items),
            CargoLabel::Feedback => text.0.clone_from(&draft.feedback),
            CargoLabel::Cell { row, value } => {
                color.set_if_neq(TextColor(if row == draft.highlighted {
                    HIGHLIGHT
                } else {
                    Color::WHITE
                }));
                let stack = &draft.rows[row];
                text.set_if_neq(Text::new(match value {
                    ColumnValue::Stack(format) => format(stack, &items),
                    ColumnValue::Selected => draft.selected[&stack.item].to_string(),
                }));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use bevy::{state::app::StatesPlugin, time::TimeUpdateStrategy};

    use super::super::test_support::{tap, tap_character};
    use super::*;
    use crate::{
        catalog::{
            faction_catalog::test_faction_catalog,
            item_catalog::{test_item_catalog, REPAIR_KIT_ID},
            ship_chassis::test_catalog,
        },
        components::{
            combat::PendingHits, common::GameName, rendering::Renderable, ships::ShipStats,
        },
        spawner::{spawn_debris, spawn_wreck},
        systems::{
            damage_system::{damage_system, delete_the_dead},
            input::{complete_wreck_search, player_input},
            map::Map,
            melee::melee_combat_system,
            pirate_ai::pirate_ai,
            player::init_player,
            ranged::{advance_projectiles, update_autofire},
            regen::{regen_health, regen_shields},
            terminal::GameLog,
            time::{increment_time, GameTime},
        },
    };

    const SCRAP: &str = "item_scrap";
    const SPICES: &str = "item_spices";

    fn menu_app() -> App {
        let mut app = App::new();
        let mut map = Map::new(2, 1);
        map.blocked_tiles[1] = false;
        app.add_plugins((MinimalPlugins, AssetPlugin::default(), StatesPlugin))
            .init_asset::<Font>()
            .init_asset_loader::<bevy::text::FontLoader>()
            .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
                16,
            )))
            .insert_resource(map)
            .insert_resource(test_catalog(1000))
            .insert_resource(test_item_catalog())
            .insert_resource(test_faction_catalog())
            .insert_resource(GameTime { tick: 7 })
            .init_resource::<GameLog>()
            .init_resource::<PendingHits>()
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<ButtonInput<Key>>()
            .insert_state(AppState::AwaitingInput)
            .add_systems(Startup, init_player)
            .add_systems(Update, pirate_ai.run_if(in_state(AppState::RunAI)))
            .add_systems(
                Update,
                (advance_projectiles, update_autofire, melee_combat_system)
                    .chain()
                    .run_if(in_state(AppState::RunCombat)),
            )
            .add_systems(Update, damage_system.run_if(in_state(AppState::RunDamage)))
            .add_systems(
                Update,
                delete_the_dead.run_if(in_state(AppState::DeleteDead)),
            )
            .add_systems(
                Update,
                (regen_shields, regen_health)
                    .chain()
                    .run_if(in_state(AppState::RunTimers)),
            )
            .add_systems(
                Update,
                player_input.run_if(in_state(AppState::AwaitingInput)),
            )
            .add_systems(
                Update,
                increment_time.run_if(in_state(AppState::IncrementTime)),
            )
            .add_systems(OnEnter(AppState::AwaitingInput), complete_wreck_search)
            .add_systems(OnEnter(AppState::InventoryMenu), setup_inventory_menu)
            .add_systems(OnEnter(AppState::DropCargo), setup_inventory_menu)
            .add_systems(
                Update,
                (inventory_menu_input, refresh_cargo_labels).chain().run_if(
                    in_state(AppState::InventoryMenu).or_else(in_state(AppState::DropCargo)),
                ),
            );
        app.update();
        app
    }

    #[test]
    fn graveyard_wrecks_reveal_cargo_only_after_a_paid_search() {
        // Sweet lord, this is truly AI coding hell
        let state = |app: &App| *app.world().resource::<State<AppState>>().get();
        for quantity in [0, 2] {
            let mut app = menu_app();
            let world = app.world_mut();
            let player = world
                .query_filtered::<Entity, With<Player>>()
                .single(world)
                .unwrap();
            let mut stock = Inventory::default();
            stock.add(SCRAP, quantity);
            let wreck = spawn_wreck(&mut world.commands(), 0, 0, stock);
            world.flush();
            if quantity > 0 {
                // Combat debris on the same tile should neither merge nor bypass the search.
                let mut debris = Inventory::default();
                debris.add(SCRAP, 4);
                spawn_debris(&mut world.commands(), 0, 0, debris);
                world.flush();
                let pile = world
                    .query_filtered::<&Inventory, (With<Debris>, Without<WreckSearchState>)>()
                    .single(world)
                    .unwrap();
                assert_eq!(pile.quantity(SCRAP), 4);
            }
            let (unsearched, unsearched_name, _) = wreck_appearance(false);
            let visible = world.get::<Renderable>(wreck).unwrap();
            assert_eq!(
                (visible.glyph, visible.fg),
                (unsearched.glyph, unsearched.fg)
            );
            assert_eq!(
                world.get::<GameName>(wreck).unwrap().name,
                unsearched_name.name
            );
            assert_eq!(
                world.get::<Inventory>(wreck).unwrap().quantity(SCRAP),
                quantity
            );

            tap(&mut app, KeyCode::KeyG);
            let world = app.world_mut();
            assert_eq!(
                world.get::<WreckSearchState>(wreck),
                Some(&WreckSearchState::Searching)
            );
            assert_eq!(world.resource::<GameTime>().tick, 7);
            assert_eq!(world.get::<WaitTimer>(player).unwrap().turns, 3);
            assert!(world.resource::<GameLog>().entries().is_empty());
            assert!(world.query::<&CargoDraft>().iter(world).next().is_none());
            assert_eq!(
                world.get::<Renderable>(wreck).unwrap().glyph,
                unsearched.glyph
            );

            advance_to_player_turn(&mut app);
            let world = app.world();
            assert_eq!(world.resource::<GameTime>().tick, 10);
            assert_eq!(world.get::<Inventory>(player).unwrap().quantity(SCRAP), 0);
            assert_eq!(
                world.get::<WreckSearchState>(wreck),
                Some(&WreckSearchState::Searched)
            );
            let message = if quantity == 0 {
                "The wreck is empty"
            } else {
                "You found salvage!"
            };
            assert!(world
                .resource::<GameLog>()
                .entries()
                .last()
                .unwrap()
                .ends_with(message));

            tap(&mut app, KeyCode::KeyG);
            assert_eq!(app.world().resource::<GameTime>().tick, 10);
            if quantity == 0 {
                assert_eq!(state(&app), AppState::AwaitingInput);
            } else {
                assert_eq!(state(&app), AppState::InventoryMenu);
                tap(&mut app, KeyCode::Escape);
                tap(&mut app, KeyCode::KeyG);
                assert_eq!(state(&app), AppState::InventoryMenu);
                tap_character(&mut app, ">");
                tap_character(&mut app, ">");
                tap(&mut app, KeyCode::Enter);
                assert_eq!(app.world().get::<WaitTimer>(player).unwrap().turns, 2);
                advance_to_player_turn(&mut app);
                assert_eq!(app.world().resource::<GameTime>().tick, 12);
                let cargo = app.world().get::<Inventory>(player).unwrap();
                assert_eq!(cargo.quantity(SCRAP), 2);
            }

            let (empty, empty_name, _) = wreck_appearance(true);
            let world = app.world();
            let visible = world.get::<Renderable>(wreck).unwrap();
            assert_eq!((visible.glyph, visible.fg), (empty.glyph, empty.fg));
            assert_eq!(world.get::<GameName>(wreck).unwrap().name, empty_name.name);
        }
    }

    #[test]
    fn held_arrow_repeats_on_player_turns_until_released() {
        let mut app = menu_app();
        let world = app.world_mut();
        let player = world
            .query_filtered::<Entity, With<Player>>()
            .single(world)
            .unwrap();
        world.get_mut::<ShipStats>(player).unwrap().speed = 1;
        let mut map = Map::new(8, 1);
        map.blocked_tiles.fill(false);
        world.insert_resource(map);
        world.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
            10,
        )));
        world
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::ArrowRight);

        let player_x = |app: &App| app.world().get::<Position>(player).unwrap().x;
        app.update();
        assert_eq!(player_x(&app), 1);
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .clear();

        for _ in 0..24 {
            app.update();
            assert_eq!(player_x(&app), 1);
        }
        app.update();
        assert_eq!(player_x(&app), 2);

        for _ in 0..9 {
            app.update();
            assert_eq!(player_x(&app), 2);
        }
        app.update();
        assert_eq!(player_x(&app), 3);

        for _ in 0..9 {
            app.update();
        }
        tap(&mut app, KeyCode::KeyI);
        assert_eq!(
            app.world().resource::<State<AppState>>().get(),
            &AppState::InventoryMenu
        );
        assert_eq!(player_x(&app), 3);

        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .release(KeyCode::ArrowRight);
        tap(&mut app, KeyCode::Escape);
        for _ in 0..25 {
            app.update();
            assert_eq!(player_x(&app), 3);
        }
        tap(&mut app, KeyCode::ArrowRight);
        assert_eq!(player_x(&app), 4);
    }

    #[test]
    fn cargo_overlay_closes_cleanly_and_returns_to_gameplay_without_a_turn() {
        let mut app = menu_app();
        let world = app.world_mut();
        let player = world
            .query_filtered::<Entity, With<Player>>()
            .single(world)
            .unwrap();
        let mut cargo = Inventory::with_capacity(1000);
        cargo.credits = 1000;
        cargo.add(REPAIR_KIT_ID, 3);
        cargo.add(SCRAP, 2);
        world.entity_mut(player).insert(cargo);

        let headings = "| Item | Qty. | Total ☼ | Total Weight | ☼ | Weight |";
        for (rows, summary) in [
            (
                "| Repair Kits | 3 | 300 | 75 | 100 | 25 | | Scrap | 2 | 20 | 20 | 10 | 10 |",
                "☼1000   Storage Capacity: 95 / 1000",
            ),
            (
                "Your cargo hold is empty.",
                "☼0   Storage Capacity: 0 / 1000",
            ),
        ] {
            let tooltip = app.world_mut().spawn(MouseTooltip).id();
            tap(&mut app, KeyCode::KeyI);
            let world = app.world_mut();
            assert_eq!(
                world.resource::<State<AppState>>().get(),
                &AppState::InventoryMenu
            );
            assert!(world.get_entity(tooltip).is_err());
            let terminal_font =
                FontSource::Handle(world.resource::<AssetServer>().load(crate::text::FONT_PATH));
            let labels: Vec<_> = world
                .query::<(&Text, &TextFont)>()
                .iter(world)
                .map(|(text, font)| {
                    assert_eq!(font.font, terminal_font);
                    text.0.as_str()
                })
                .collect();
            for label in ["Ship Cargo", summary, "D: Drop cargo   Esc: Close"] {
                assert!(labels.contains(&label), "missing {label}");
            }
            let (grid, children) = world
                .query::<(&Node, &Children)>()
                .iter(world)
                .find(|(node, _)| node.display == Display::Grid)
                .unwrap();
            assert_eq!(grid.grid_template_columns.len(), 13); // 6 cells and 7 pipes per row
            let cells: Vec<_> = children
                .iter()
                .filter_map(|child| world.get::<Text>(child))
                .map(|text| text.0.as_str())
                .collect();
            assert_eq!(cells.join(" "), format!("{headings} {rows}"));

            tap(&mut app, KeyCode::ArrowRight);
            tap(&mut app, KeyCode::Escape);
            let world = app.world_mut();
            assert_eq!(
                world.resource::<State<AppState>>().get(),
                &AppState::AwaitingInput
            );
            assert_eq!(world.query::<&Node>().iter(world).count(), 0);
            assert_eq!(world.resource::<GameTime>().tick, 7);
            assert_eq!(
                world.get::<Position>(player).unwrap(),
                &Position { x: 0, y: 0 }
            );
            assert_eq!(world.get::<WaitTimer>(player).unwrap().turns, 0);

            // Reopening must read the current real stacks, even in a hold with only hidden cargo.
            let mut hidden_only = Inventory::with_capacity(1000);
            hidden_only.add_hidden(SPICES, 3);
            world.entity_mut(player).insert(hidden_only);
        }

        tap(&mut app, KeyCode::ArrowRight);
        let world = app.world();
        assert_eq!(
            world.get::<Position>(player).unwrap(),
            &Position { x: 1, y: 0 }
        );
        assert_eq!(world.resource::<State<AppState>>().get(), &AppState::RunAI);
    }

    #[test]
    fn drop_selection_discards_exact_quantities_without_placing_cargo_on_the_map() {
        let mut app = menu_app();
        let world = app.world_mut();
        let player = world
            .query_filtered::<Entity, With<Player>>()
            .single(world)
            .unwrap();
        let mut cargo = Inventory::with_capacity(1000);
        cargo.credits = 500;
        cargo.add(SCRAP, 3);
        cargo.add(REPAIR_KIT_ID, 1);
        cargo.add_hidden(SPICES, 2);
        world.entity_mut(player).insert(cargo);
        let pile = drop_scrap(world, 4);

        tap(&mut app, KeyCode::KeyI);
        tap(&mut app, KeyCode::KeyD);
        assert_eq!(
            app.world().resource::<State<AppState>>().get(),
            &AppState::DropCargo
        );
        tap_character(&mut app, "<"); // Already at zero.
        tap_character(&mut app, ">");
        tap_character(&mut app, ">"); // Only one kit is available.
        tap(&mut app, KeyCode::ArrowDown);
        tap_character(&mut app, ">");
        tap_character(&mut app, ">");
        tap_character(&mut app, "<");

        let world = app.world_mut();
        assert_eq!(
            world
                .get::<Inventory>(player)
                .unwrap()
                .used_weight(world.resource::<ItemCatalog>()),
            55
        );
        let labels: Vec<_> = world
            .query::<&Text>()
            .iter(world)
            .map(|t| t.0.as_str())
            .collect();
        assert!(labels.contains(&"Drop Cargo"));
        assert!(labels.contains(&"Projected Storage: 20 / 1000\nDropped items are lost."));
        assert!(labels.contains(&SELECTION_HINTS));
        assert!(!labels.contains(&"Spices"));
        assert!(!labels.contains(&"Ship Cargo"));
        let selected: Vec<_> = world
            .query::<(&CargoLabel, &Text, &TextColor)>()
            .iter(world)
            .filter_map(|(label, text, color)| match label {
                CargoLabel::Cell {
                    row,
                    value: ColumnValue::Selected,
                } => Some((*row, text.0.as_str(), color.0)),
                _ => None,
            })
            .collect();
        assert_eq!(selected.len(), 2);
        assert!(selected.contains(&(0, "1", Color::WHITE)));
        assert!(selected.contains(&(1, "1", HIGHLIGHT)));

        tap(&mut app, KeyCode::Enter);
        let world = app.world_mut();
        assert_eq!(
            world.resource::<State<AppState>>().get(),
            &AppState::InventoryMenu
        );
        assert_eq!(world.query::<&CargoDraft>().iter(world).count(), 0);
        let cargo = world.get::<Inventory>(player).unwrap();
        assert_eq!(cargo.stacks().len(), 1);
        assert_eq!(cargo.quantity(SCRAP), 2);
        assert!(world
            .query::<&Text>()
            .iter(world)
            .any(|t| t.0 == "☼500   Storage Capacity: 20 / 1000"));
        assert_eq!(world.query::<&Position>().iter(world).count(), 2);
        assert_eq!(
            world
                .query_filtered::<Entity, With<Debris>>()
                .single(world)
                .unwrap(),
            pile
        );
        let stock = world.get::<Inventory>(pile).unwrap();
        assert_eq!(stock.quantity(SCRAP), 4);
        assert_eq!(world.resource::<GameTime>().tick, 7);
        assert_eq!(world.get::<WaitTimer>(player).unwrap().turns, 0);
    }

    #[test]
    fn cancel_and_empty_drop_selection_leave_player_cargo_unchanged() {
        let mut app = menu_app();
        tap(&mut app, KeyCode::KeyI);
        tap(&mut app, KeyCode::KeyD);
        tap_character(&mut app, ">");
        tap(&mut app, KeyCode::Escape);
        assert_eq!(
            app.world().resource::<State<AppState>>().get(),
            &AppState::InventoryMenu
        );
        tap(&mut app, KeyCode::KeyD);
        tap(&mut app, KeyCode::Enter); // The cancelled quantity was cleared.
        let world = app.world_mut();
        let player = world
            .query_filtered::<Entity, With<Player>>()
            .single(world)
            .unwrap();
        assert_eq!(
            world
                .get::<Inventory>(player)
                .unwrap()
                .used_weight(world.resource::<ItemCatalog>()),
            50
        );
        assert_eq!(
            world.resource::<State<AppState>>().get(),
            &AppState::InventoryMenu
        );

        world
            .entity_mut(player)
            .insert(Inventory::with_capacity(1000));
        tap(&mut app, KeyCode::KeyD);
        tap(&mut app, KeyCode::ArrowDown);
        tap_character(&mut app, ">");
        let world = app.world_mut();
        assert!(world
            .query::<&Text>()
            .iter(world)
            .any(|t| t.0 == "No items"));
        tap(&mut app, KeyCode::Enter);
        tap(&mut app, KeyCode::Escape);
        let world = app.world_mut();
        assert_eq!(
            world.resource::<State<AppState>>().get(),
            &AppState::AwaitingInput
        );
        assert_eq!(world.query::<&Node>().iter(world).count(), 0);
        assert!(world.get::<Inventory>(player).unwrap().stacks().is_empty());
        assert_eq!(world.query::<&Position>().iter(world).count(), 1);
        assert_eq!(world.resource::<GameTime>().tick, 7);
    }

    #[test]
    fn pickup_edits_only_the_same_tile_draft() {
        let mut app = menu_app();
        let mut stock = Inventory::default();
        stock.add(SCRAP, 4);
        stock.add(REPAIR_KIT_ID, 2);
        stock.add_hidden(SPICES, 10);
        let wreck = app
            .world_mut()
            .spawn((Debris, Position { x: 1, y: 0 }, stock))
            .id();

        tap(&mut app, KeyCode::KeyG);
        assert_eq!(
            app.world().resource::<State<AppState>>().get(),
            &AppState::AwaitingInput
        );
        let initial_log = app.world().resource::<GameLog>().entries().to_vec();
        app.world_mut().get_mut::<Position>(wreck).unwrap().x = 0;
        tap(&mut app, KeyCode::KeyG);
        tap_character(&mut app, "<"); // Already at zero.
        for _ in 0..3 {
            tap_character(&mut app, ">");
        }
        tap(&mut app, KeyCode::ArrowDown);
        tap_character(&mut app, ">");
        tap_character(&mut app, ">");
        tap_character(&mut app, "<");
        tap(&mut app, KeyCode::ArrowUp);

        let world = app.world_mut();
        let draft = world.query::<&CargoDraft>().single(world).unwrap();
        assert_eq!(draft.action, CargoAction::Pickup(wreck));
        assert_eq!(draft.rows.len(), 2);
        assert_eq!(draft.rows[draft.highlighted].item.as_str(), REPAIR_KIT_ID);
        assert_eq!(draft.selected[REPAIR_KIT_ID], 2);
        assert_eq!(draft.selected[SCRAP], 1);
        for (label, text, color) in world
            .query::<(&CargoLabel, &Text, &TextColor)>()
            .iter(world)
        {
            match *label {
                CargoLabel::Summary => assert_eq!(
                    text.0,
                    "Projected Storage: 110 / 1000\nPickup time: 3 ticks"
                ),
                CargoLabel::Feedback => assert!(text.0.is_empty()),
                CargoLabel::Cell { row, value } => {
                    assert_eq!(color.0, if row == 0 { HIGHLIGHT } else { Color::WHITE });
                    if matches!(value, ColumnValue::Selected) {
                        assert_eq!(text.0, if row == 0 { "2" } else { "1" });
                    }
                }
            }
        }
        tap(&mut app, KeyCode::Escape);
        tap(&mut app, KeyCode::KeyG);
        let world = app.world_mut();
        let draft = world.query::<&CargoDraft>().single(world).unwrap();
        assert!(draft.selected.values().all(|&qty| qty == 0));
        assert_eq!(draft.rows[0].quantity, 2);
        assert_eq!(draft.rows[1].quantity, 4);
        tap(&mut app, KeyCode::Enter);
        let world = app.world_mut();
        assert_eq!(
            world.resource::<State<AppState>>().get(),
            &AppState::AwaitingInput
        );
        assert_eq!(world.query::<&CargoDraft>().iter(world).count(), 0);
        let (cargo, timer) = world
            .query_filtered::<(&Inventory, &WaitTimer), With<Player>>()
            .single(world)
            .unwrap();
        assert_eq!(
            (
                cargo.used_weight(world.resource::<ItemCatalog>()),
                timer.turns,
                world.resource::<GameTime>().tick
            ),
            (50, 0, 7)
        );
        assert_eq!(world.resource::<GameLog>().entries(), initial_log);
    }

    #[test]
    fn pickup_logs_one_generic_message_for_multiple_stacks() {
        let mut app = menu_app();
        let mut stock = Inventory::default();
        stock.add(REPAIR_KIT_ID, 1);
        stock.add(SCRAP, 1);
        app.world_mut()
            .spawn((Debris, Position { x: 0, y: 0 }, stock));

        tap(&mut app, KeyCode::KeyG);
        tap_character(&mut app, ">");
        tap(&mut app, KeyCode::ArrowDown);
        tap_character(&mut app, ">");
        tap(&mut app, KeyCode::Enter);

        assert_eq!(
            app.world().resource::<GameLog>().entries(),
            ["Turn     7:  You have picked up items"]
        );
    }

    #[test]
    fn empty_wreck_accepts_navigation_and_both_free_exits() {
        let mut app = menu_app();
        app.world_mut()
            .spawn((Debris, Position { x: 0, y: 0 }, Inventory::default()));
        for exit in [KeyCode::Escape, KeyCode::Enter] {
            tap(&mut app, KeyCode::KeyG);
            tap(&mut app, KeyCode::ArrowDown);
            tap_character(&mut app, ">");
            let world = app.world_mut();
            assert!(world
                .query::<&Text>()
                .iter(world)
                .any(|text| text.0 == "No items"));
            let name = world
                .query_filtered::<&GameName, With<Debris>>()
                .single(world)
                .unwrap();
            assert_eq!(name.name, "Looted Debris");
            tap(&mut app, exit);
            assert_eq!(
                app.world().resource::<State<AppState>>().get(),
                &AppState::AwaitingInput
            );
        }
    }

    fn drop_scrap(world: &mut World, units: u32) -> Entity {
        let mut stock = Inventory::default();
        stock.add(SCRAP, units);
        spawn_debris(&mut world.commands(), 0, 0, stock);
        world.flush();
        world
            .query_filtered::<Entity, With<Debris>>()
            .single(world)
            .unwrap()
    }

    fn advance_to_player_turn(app: &mut App) {
        for _ in 0..32 {
            app.update();
            if app.world().resource::<State<AppState>>().get() == &AppState::AwaitingInput {
                return;
            }
        }
        panic!("action did not return to player input");
    }

    #[test]
    fn catalog_only_item_can_be_picked_up_and_displayed() {
        let mut app = menu_app();
        let item = "item_coil";
        let mut stock = Inventory::default();
        stock.add(item, 2);
        app.world_mut()
            .spawn((Debris, Position { x: 0, y: 0 }, stock));

        tap(&mut app, KeyCode::KeyG);
        tap_character(&mut app, ">");
        tap_character(&mut app, ">");
        let world = app.world_mut();
        assert!(world
            .query::<&Text>()
            .iter(world)
            .any(|text| { text.0 == "Projected Storage: 84 / 1000\nPickup time: 2 ticks" }));
        tap(&mut app, KeyCode::Enter);
        advance_to_player_turn(&mut app);
        assert_eq!(app.world().resource::<GameTime>().tick, 9);

        tap(&mut app, KeyCode::KeyI);
        let world = app.world_mut();
        let cargo = world
            .query_filtered::<&Inventory, With<Player>>()
            .single(world)
            .unwrap();
        assert_eq!(cargo.quantity(item), 2);
        let (_, children) = world
            .query::<(&Node, &Children)>()
            .iter(world)
            .find(|(node, _)| node.display == Display::Grid)
            .unwrap();
        let cells = children
            .iter()
            .filter_map(|child| world.get::<Text>(child))
            .map(|text| text.0.as_str())
            .collect::<Vec<_>>()
            .join(" ");
        assert!(
            cells.contains("| Alloy Coils | 2 | 80 | 34 | 40 | 17 |"),
            "{cells}"
        );
    }

    #[test]
    fn over_capacity_pickup_can_be_revised_to_an_exact_fit() {
        let mut app = menu_app();
        let world = app.world_mut();
        let player = world
            .query_filtered::<Entity, With<Player>>()
            .single(world)
            .unwrap();
        let mut cargo = Inventory::with_capacity(1000);
        cargo.add(SCRAP, 97);
        world.entity_mut(player).insert(cargo);
        let pile = drop_scrap(world, 5);
        tap(&mut app, KeyCode::KeyG);
        for _ in 0..4 {
            tap_character(&mut app, ">");
        }
        tap(&mut app, KeyCode::Enter);
        let world = app.world_mut();
        assert!(world
            .query::<&Text>()
            .iter(world)
            .any(|t| t.0.contains("Not enough storage: 1010 / 1000")));
        assert_eq!(
            world
                .get::<Inventory>(player)
                .unwrap()
                .used_weight(world.resource::<ItemCatalog>()),
            970
        );
        assert_eq!(
            world.get::<Inventory>(pile).unwrap().stacks()[0].quantity,
            5
        );
        assert_eq!(world.get::<WaitTimer>(player).unwrap().turns, 0);
        assert!(world.resource::<GameLog>().entries().is_empty());

        tap_character(&mut app, "<");
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::Enter);
        app.update();
        app.update();
        let world = app.world_mut();
        assert_eq!(world.resource::<State<AppState>>().get(), &AppState::RunAI);
        assert_eq!(world.query::<&CargoDraft>().iter(world).count(), 0);
        assert_eq!(
            world
                .get::<Inventory>(player)
                .unwrap()
                .used_weight(world.resource::<ItemCatalog>()),
            1000
        );
        assert_eq!(world.get::<WaitTimer>(player).unwrap().turns, 3);
        assert_eq!(
            world.get::<Inventory>(pile).unwrap().stacks()[0].quantity,
            2
        );
        assert_eq!(world.get::<GameName>(pile).unwrap().name, "Debris");
        assert_eq!(
            world.resource::<GameLog>().entries(),
            ["Turn     7:  You have picked up 3x Scrap"]
        );
        advance_to_player_turn(&mut app);
        assert_eq!(app.world().resource::<GameTime>().tick, 10);
        assert_eq!(
            app.world().get::<Inventory>(pile).unwrap().stacks()[0].quantity,
            2
        );
    }

    #[test]
    fn confirm_rechecks_stock_and_new_drops_restore_the_same_looted_pile() {
        let mut app = menu_app();
        let pile = drop_scrap(app.world_mut(), 2);
        tap(&mut app, KeyCode::KeyG);
        tap_character(&mut app, ">");
        tap_character(&mut app, ">");
        let mut reduced_stock = Inventory::default();
        reduced_stock.add(SCRAP, 1);
        app.world_mut().entity_mut(pile).insert(reduced_stock);
        tap(&mut app, KeyCode::Enter);
        let world = app.world_mut();
        assert!(world
            .query::<&Text>()
            .iter(world)
            .any(|t| t.0.contains("only 1 available")));
        assert_eq!(
            world.get::<Inventory>(pile).unwrap().stacks()[0].quantity,
            1
        );
        tap_character(&mut app, "<");
        tap(&mut app, KeyCode::Enter);
        let world = app.world_mut();
        assert!(world.get::<Inventory>(pile).unwrap().stacks().is_empty());
        assert_eq!(world.get::<GameName>(pile).unwrap().name, "Looted Debris");
        assert_eq!(
            world.get::<Renderable>(pile).unwrap().fg,
            Color::from(bevy::color::palettes::css::GRAY)
        );
        assert_eq!(drop_scrap(world, 3), pile);
        assert_eq!(world.get::<GameName>(pile).unwrap().name, "Debris");
        assert_eq!(
            world.get::<Renderable>(pile).unwrap().fg,
            Color::from(bevy::color::palettes::css::GOLD)
        );

        advance_to_player_turn(&mut app);
        tap(&mut app, KeyCode::KeyG);
        tap_character(&mut app, ">");
        tap(&mut app, KeyCode::Enter);
        assert_eq!(
            app.world().get::<Inventory>(pile).unwrap().stacks()[0].quantity,
            2
        );
    }

    #[test]
    fn moved_or_missing_target_closes_without_cost() {
        for despawn in [false, true] {
            let mut app = menu_app();
            let pile = drop_scrap(app.world_mut(), 2);
            tap(&mut app, KeyCode::KeyG);
            tap_character(&mut app, ">");
            if despawn {
                app.world_mut().despawn(pile);
            } else {
                app.world_mut().get_mut::<Position>(pile).unwrap().x = 1;
            }
            tap(&mut app, KeyCode::Enter);
            let world = app.world_mut();
            assert_eq!(
                world.resource::<State<AppState>>().get(),
                &AppState::AwaitingInput
            );
            let (cargo, timer) = world
                .query_filtered::<(&Inventory, &WaitTimer), With<Player>>()
                .single(world)
                .unwrap();
            assert_eq!(
                (
                    cargo.used_weight(world.resource::<ItemCatalog>()),
                    timer.turns
                ),
                (50, 0)
            );
        }
    }
}
