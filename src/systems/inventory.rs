use std::collections::HashMap;

use bevy::{input::keyboard::Key, prelude::*};

use crate::{
    components::{
        inventory::{Debris, Inventory, ItemKind, ItemStack, TransferError},
        map::Position,
        rendering::MouseTooltip,
        ships::Player,
        timers::WaitTimer,
    },
    text::default_textstyle,
    AppState,
};

const TABLE_FONT_SIZE: f32 = 16.0;
// Ac437 IBM BIOS advances each character by 666 of its 800 units per em.
const CHAR_WIDTH: f32 = TABLE_FONT_SIZE * 666.0 / 800.0;
const ACCENT: Color = Color::srgb(0.68, 0.80, 0.90);
const HIGHLIGHT: Color = Color::srgb(1.0, 0.82, 0.35);
const PICKUP_TICKS_PER_UNIT: u64 = 1;

#[derive(Component)]
pub struct PickupDraft {
    target: Entity,
    rows: Vec<ItemStack>,
    highlighted: usize,
    selected: HashMap<ItemKind, u32>,
    feedback: String,
}

impl PickupDraft {
    pub fn new(target: Entity, stock: &Inventory) -> Self {
        let mut rows = stock.stacks().to_vec();
        rows.sort_by_key(|stack| stack.kind.name());
        let selected = rows.iter().map(|stack| (stack.kind, 0)).collect();
        Self {
            target,
            rows,
            highlighted: 0,
            selected,
            feedback: String::new(),
        }
    }

    fn summary(&self, cargo: &Inventory) -> String {
        let units: u64 = self.selected.values().map(|&qty| u64::from(qty)).sum();
        let extra_weight: u64 = self
            .selected
            .iter()
            .map(|(kind, &qty)| u64::from(kind.unit_weight()) * u64::from(qty))
            .sum();
        format!(
            "Projected Storage: {} / {}\nPickup time: {} ticks",
            cargo.used_weight() + extra_weight,
            cargo.capacity,
            units * PICKUP_TICKS_PER_UNIT
        )
    }
}

#[derive(Component)]
pub(crate) enum PickupLabel {
    Summary,
    Feedback,
    Cell { row: usize, value: ColumnValue },
}

#[derive(Clone, Copy)]
pub(crate) enum ColumnValue {
    Stack(fn(&ItemStack) -> String),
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
    value: ColumnValue::Stack(|stack| stack.kind.name().to_owned()),
};

const CARGO_COLUMNS: &[CargoColumn] = &[
    ITEM_COLUMN,
    CargoColumn {
        heading: "Qty.",
        fixed_chars: Some(6),
        value: ColumnValue::Stack(|stack| stack.quantity.to_string()),
    },
    CargoColumn {
        heading: "Total Value",
        fixed_chars: None,
        value: ColumnValue::Stack(|stack| stack.total_value().to_string()),
    },
    CargoColumn {
        heading: "Total Weight",
        fixed_chars: None,
        value: ColumnValue::Stack(|stack| stack.total_weight().to_string()),
    },
    CargoColumn {
        heading: "Value",
        fixed_chars: None,
        value: ColumnValue::Stack(|stack| stack.kind.base_value().to_string()),
    },
    CargoColumn {
        heading: "Weight",
        fixed_chars: None,
        value: ColumnValue::Stack(|stack| stack.kind.unit_weight().to_string()),
    },
];

const PICKUP_COLUMNS: &[CargoColumn] = &[
    ITEM_COLUMN,
    CargoColumn {
        heading: "Available",
        fixed_chars: None,
        value: ColumnValue::Stack(|stack| stack.quantity.to_string()),
    },
    CargoColumn {
        heading: "Selected",
        fixed_chars: None,
        value: ColumnValue::Selected,
    },
];

pub fn setup_inventory_menu(
    mut commands: Commands,
    assets: Res<AssetServer>,
    cargo: Single<&Inventory, With<Player>>,
    drafts: Query<&PickupDraft>,
) {
    // Hover updates pause in this state, so clear the tooltip from the last map frame.
    commands.despawn_all::<With<MouseTooltip>>();
    let font = default_textstyle(assets)
        .with_font_size(TABLE_FONT_SIZE)
        .with_font_smoothing(FontSmoothing::None);
    let draft = drafts.single().ok();
    let (title, columns, rows, empty_message, hints) = match draft {
        Some(draft) => (
            "Debris Pickup",
            PICKUP_COLUMNS,
            draft.rows.as_slice(),
            "No items",
            "Up/Down: Row   < >: Qty   Esc: Cancel   Enter: Confirm",
        ),
        None => (
            "Ship Cargo",
            CARGO_COLUMNS,
            cargo.stacks(),
            "Your cargo hold is empty.",
            "Esc: Close",
        ),
    };

    commands
        .spawn((
            DespawnOnExit(AppState::InventoryMenu),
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
                                    Text::new(draft.summary(&cargo)),
                                    font.clone(),
                                    PickupLabel::Summary,
                                ));
                            } else {
                                bar.spawn((
                                    Text::new(format!(
                                        "Storage Capacity: {} / {}",
                                        cargo.used_weight(),
                                        cargo.capacity
                                    )),
                                    font.clone(),
                                ));
                            }
                        });
                    spawn_cargo_table(panel, &font, columns, rows, empty_message, draft.is_some());
                    if draft.is_some() {
                        panel.spawn((
                            Text::new(""),
                            font.clone(),
                            TextColor(HIGHLIGHT),
                            PickupLabel::Feedback,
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

fn spawn_cargo_table(
    panel: &mut ChildSpawnerCommands,
    font: &TextFont,
    columns: &[CargoColumn],
    rows: &[ItemStack],
    empty_message: &str,
    selectable: bool,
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
            spawn_cargo_row(table, font, columns, None, None);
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
    pickup_row: Option<usize>,
) {
    let pipe = || (Text::new("|"), font.clone(), TextColor(ACCENT));
    table.spawn(pipe());
    for column in columns {
        let (text, color, layout) = match stack {
            Some(stack) => {
                let value = match column.value {
                    ColumnValue::Stack(value) => value(stack),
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
        if let Some(index) = pickup_row {
            cell.insert(PickupLabel::Cell {
                row: index,
                value: column.value,
            });
        }
        table.spawn(pipe());
    }
}

pub fn inventory_menu_input(
    mut commands: Commands,
    keys: Res<ButtonInput<KeyCode>>,
    characters: Res<ButtonInput<Key>>,
    mut drafts: Query<&mut PickupDraft>,
    mut wrecks: Query<(&Position, &mut Inventory), (With<Debris>, Without<Player>)>,
    mut player: Single<(&Position, &mut Inventory, &mut WaitTimer), With<Player>>,
    mut next_state: ResMut<NextState<AppState>>,
) {
    if keys.just_pressed(KeyCode::Escape) {
        next_state.set(AppState::AwaitingInput);
        return;
    }
    let Ok(mut draft) = drafts.single_mut() else {
        return;
    };
    let Ok((wreck_position, mut stock)) = wrecks.get_mut(draft.target) else {
        next_state.set(AppState::AwaitingInput);
        return;
    };
    let (player_position, cargo, wait) = &mut *player;
    if wreck_position != *player_position {
        next_state.set(AppState::AwaitingInput);
        return;
    }
    if keys.just_pressed(KeyCode::Enter) {
        match stock.transfer_to(cargo, &draft.selected) {
            Ok(0) => next_state.set(AppState::AwaitingInput),
            Ok(units) => {
                if stock.stacks().is_empty() {
                    commands
                        .entity(draft.target)
                        .insert(crate::spawner::debris_appearance(true));
                }
                wait.turns += units * PICKUP_TICKS_PER_UNIT;
                next_state.set(AppState::RunAI);
            }
            Err(TransferError::CapacityExceeded {
                projected_weight,
                capacity,
            }) => {
                draft.feedback = format!("Not enough storage: {projected_weight} / {capacity}.");
            }
            Err(TransferError::InsufficientStock {
                kind,
                requested,
                available,
            }) => {
                for row in &mut draft.rows {
                    row.quantity = stock
                        .stacks()
                        .iter()
                        .find(|s| s.kind == row.kind)
                        .map_or(0, |s| s.quantity);
                }
                draft.feedback = format!(
                    "{}: selected {requested}, only {available} available.",
                    kind.name()
                );
            }
        }
        return;
    }
    let Some(stack) = draft.rows.get(draft.highlighted) else {
        return;
    };
    let (kind, available) = (stack.kind, stack.quantity);
    if keys.just_pressed(KeyCode::ArrowUp) {
        draft.highlighted = draft.highlighted.saturating_sub(1);
    } else if keys.just_pressed(KeyCode::ArrowDown) {
        draft.highlighted = (draft.highlighted + 1).min(draft.rows.len() - 1);
    } else if characters.just_pressed(Key::Character("<".into())) {
        draft.feedback.clear();
        let qty = draft.selected.get_mut(&kind).unwrap();
        *qty = qty.saturating_sub(1);
    } else if characters.just_pressed(Key::Character(">".into())) {
        draft.feedback.clear();
        let qty = draft.selected.get_mut(&kind).unwrap();
        if *qty < available {
            *qty += 1;
        }
    }
}

pub fn refresh_pickup_labels(
    drafts: Query<&PickupDraft, Changed<PickupDraft>>,
    cargo: Single<&Inventory, With<Player>>,
    mut labels: Query<(&PickupLabel, &mut Text, &mut TextColor)>,
) {
    let Ok(draft) = drafts.single() else { return };
    for (label, mut text, mut color) in &mut labels {
        match *label {
            PickupLabel::Summary => text.0 = draft.summary(&cargo),
            PickupLabel::Feedback => text.0.clone_from(&draft.feedback),
            PickupLabel::Cell { row, value } => {
                color.set_if_neq(TextColor(if row == draft.highlighted {
                    HIGHLIGHT
                } else {
                    Color::WHITE
                }));
                let stack = &draft.rows[row];
                text.set_if_neq(Text::new(match value {
                    ColumnValue::Stack(format) => format(stack),
                    ColumnValue::Selected => draft.selected[&stack.kind].to_string(),
                }));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        components::{common::GameName, rendering::Renderable},
        spawner::spawn_debris,
        systems::{
            damage_system::{damage_system, delete_the_dead},
            input::player_input,
            map::Map,
            melee::melee_combat_system,
            pirate_ai::pirate_ai,
            player::init_player,
            regen::regen_health,
            terminal::GameLog,
            time::{increment_time, GameTime},
        },
    };
    use bevy::{state::app::StatesPlugin, time::TimeUpdateStrategy};
    use std::time::Duration;

    fn tap(app: &mut App, key: KeyCode) {
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(key);
        app.update();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .reset(key);
        app.update(); // Apply the state requested on the keypress.
    }

    fn tap_character(app: &mut App, character: &str) {
        let key = Key::Character(character.into());
        app.world_mut()
            .resource_mut::<ButtonInput<Key>>()
            .press(key.clone());
        app.update();
        app.world_mut()
            .resource_mut::<ButtonInput<Key>>()
            .reset(key);
        app.update();
    }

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
            .insert_resource(GameTime { tick: 7 })
            .init_resource::<GameLog>()
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<ButtonInput<Key>>()
            .insert_state(AppState::AwaitingInput)
            .add_systems(Startup, init_player)
            .add_systems(Update, pirate_ai.run_if(in_state(AppState::RunAI)))
            .add_systems(
                Update,
                melee_combat_system.run_if(in_state(AppState::RunCombat)),
            )
            .add_systems(Update, damage_system.run_if(in_state(AppState::RunDamage)))
            .add_systems(
                Update,
                delete_the_dead.run_if(in_state(AppState::DeleteDead)),
            )
            .add_systems(Update, regen_health.run_if(in_state(AppState::RunTimers)))
            .add_systems(
                Update,
                player_input.run_if(in_state(AppState::AwaitingInput)),
            )
            .add_systems(
                Update,
                increment_time.run_if(in_state(AppState::IncrementTime)),
            )
            .add_systems(OnEnter(AppState::InventoryMenu), setup_inventory_menu)
            .add_systems(
                Update,
                (inventory_menu_input, refresh_pickup_labels)
                    .chain()
                    .run_if(in_state(AppState::InventoryMenu)),
            );
        app.update();
        app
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
        cargo.add(ItemKind::RepairKit, 3);
        cargo.add(ItemKind::Scrap, 2);
        world.entity_mut(player).insert(cargo);

        let headings = "| Item | Qty. | Total Value | Total Weight | Value | Weight |";
        for (rows, capacity) in [
            (
                "| Repair Kit | 3 | 300 | 75 | 100 | 25 | | Scrap | 2 | 20 | 20 | 10 | 10 |",
                "Storage Capacity: 95 / 1000",
            ),
            ("Your cargo hold is empty.", "Storage Capacity: 0 / 1000"),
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
            for label in ["Ship Cargo", capacity, "Esc: Close"] {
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
            hidden_only.add_hidden(ItemKind::Spices, 3);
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
    fn pickup_edits_only_the_same_tile_draft() {
        let mut app = menu_app();
        let mut stock = Inventory::default();
        stock.add(ItemKind::Scrap, 4);
        stock.add(ItemKind::RepairKit, 2);
        stock.add_hidden(ItemKind::Spices, 10);
        let wreck = app
            .world_mut()
            .spawn((Debris, Position { x: 1, y: 0 }, stock))
            .id();

        tap(&mut app, KeyCode::KeyG);
        assert_eq!(
            app.world().resource::<State<AppState>>().get(),
            &AppState::AwaitingInput
        );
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
        let draft = world.query::<&PickupDraft>().single(world).unwrap();
        assert_eq!(draft.target, wreck);
        assert_eq!(draft.rows.len(), 2);
        assert_eq!(draft.rows[draft.highlighted].kind, ItemKind::RepairKit);
        assert_eq!(draft.selected[&ItemKind::RepairKit], 2);
        assert_eq!(draft.selected[&ItemKind::Scrap], 1);
        for (label, text, color) in world
            .query::<(&PickupLabel, &Text, &TextColor)>()
            .iter(world)
        {
            match *label {
                PickupLabel::Summary => assert_eq!(
                    text.0,
                    "Projected Storage: 110 / 1000\nPickup time: 3 ticks"
                ),
                PickupLabel::Feedback => assert!(text.0.is_empty()),
                PickupLabel::Cell { row, value } => {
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
        let draft = world.query::<&PickupDraft>().single(world).unwrap();
        assert!(draft.selected.values().all(|&qty| qty == 0));
        assert_eq!(draft.rows[0].quantity, 2);
        assert_eq!(draft.rows[1].quantity, 4);
        tap(&mut app, KeyCode::Enter);
        let world = app.world_mut();
        assert_eq!(
            world.resource::<State<AppState>>().get(),
            &AppState::AwaitingInput
        );
        assert_eq!(world.query::<&PickupDraft>().iter(world).count(), 0);
        let (cargo, timer) = world
            .query_filtered::<(&Inventory, &WaitTimer), With<Player>>()
            .single(world)
            .unwrap();
        assert_eq!(
            (
                cargo.used_weight(),
                timer.turns,
                world.resource::<GameTime>().tick
            ),
            (50, 0, 7)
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
        stock.add(ItemKind::Scrap, units);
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
        panic!("pickup did not return to player input");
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
        cargo.add(ItemKind::Scrap, 97);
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
        assert_eq!(world.get::<Inventory>(player).unwrap().used_weight(), 970);
        assert_eq!(
            world.get::<Inventory>(pile).unwrap().stacks()[0].quantity,
            5
        );
        assert_eq!(world.get::<WaitTimer>(player).unwrap().turns, 0);

        tap_character(&mut app, "<");
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::Enter);
        app.update();
        app.update();
        let world = app.world_mut();
        assert_eq!(world.resource::<State<AppState>>().get(), &AppState::RunAI);
        assert_eq!(world.query::<&PickupDraft>().iter(world).count(), 0);
        assert_eq!(world.get::<Inventory>(player).unwrap().used_weight(), 1000);
        assert_eq!(world.get::<WaitTimer>(player).unwrap().turns, 3);
        assert_eq!(
            world.get::<Inventory>(pile).unwrap().stacks()[0].quantity,
            2
        );
        assert_eq!(world.get::<GameName>(pile).unwrap().name, "Debris");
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
        reduced_stock.add(ItemKind::Scrap, 1);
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
            assert_eq!((cargo.used_weight(), timer.turns), (50, 0));
        }
    }
}
