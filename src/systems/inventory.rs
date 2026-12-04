use bevy::prelude::*;

use crate::{
    components::{
        inventory::{Inventory, ItemStack},
        rendering::MouseTooltip,
        ships::{Player, ShipStats},
    },
    text::default_textstyle,
    AppState,
};

const TABLE_FONT_SIZE: f32 = 16.0;
// Ac437 IBM BIOS advances each character by 666 of its 800 units per em.
const CHAR_WIDTH: f32 = TABLE_FONT_SIZE * 666.0 / 800.0;
const ACCENT: Color = Color::srgb(0.68, 0.80, 0.90);

struct CargoColumn {
    heading: &'static str,
    fixed_chars: Option<u16>,
    value: fn(&ItemStack) -> String,
}

const CARGO_COLUMNS: &[CargoColumn] = &[
    CargoColumn {
        heading: "Item",
        fixed_chars: None,
        value: |stack| stack.kind.name().to_owned(),
    },
    CargoColumn {
        heading: "Qty.",
        fixed_chars: Some(6),
        value: |stack| stack.quantity.to_string(),
    },
    CargoColumn {
        heading: "Total Value",
        fixed_chars: None,
        value: |stack| stack.total_value().to_string(),
    },
    CargoColumn {
        heading: "Total Weight",
        fixed_chars: None,
        value: |stack| stack.total_weight().to_string(),
    },
    CargoColumn {
        heading: "Value",
        fixed_chars: None,
        value: |stack| stack.kind.base_value().to_string(),
    },
    CargoColumn {
        heading: "Weight",
        fixed_chars: None,
        value: |stack| stack.kind.unit_weight().to_string(),
    },
];

pub fn setup_inventory_menu(
    mut commands: Commands,
    assets: Res<AssetServer>,
    player: Single<(&Inventory, &ShipStats), With<Player>>,
) {
    // Hover updates pause in this state, so clear the tooltip from the last map frame.
    commands.despawn_all::<With<MouseTooltip>>();
    let (cargo, stats) = *player;
    let font = default_textstyle(assets)
        .with_font_size(TABLE_FONT_SIZE)
        .with_font_smoothing(FontSmoothing::None);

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
                            bar.spawn((Text::new("Ship Cargo"), font.clone().with_font_size(24.0)));
                            bar.spawn((
                                Text::new(format!(
                                    "Storage Capacity: {} / {}",
                                    cargo.used_weight(),
                                    stats.storage
                                )),
                                font.clone(),
                            ));
                        });
                    spawn_cargo_table(panel, &font, cargo);
                    panel.spawn((
                        Node {
                            margin: UiRect::top(Val::Auto),
                            padding: UiRect::axes(Val::Px(16.0), Val::Px(12.0)),
                            ..default()
                        },
                        Text::new("Esc: Close"),
                        font,
                        TextColor(ACCENT),
                    ));
                });
        });
}

fn spawn_cargo_table(panel: &mut ChildSpawnerCommands, font: &TextFont, cargo: &Inventory) {
    let mut tracks = vec![GridTrack::max_content()]; // Leading pipe
    for column in CARGO_COLUMNS {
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
            spawn_cargo_row(table, font, None);
            table.spawn((
                Node {
                    grid_column: GridPlacement::start_end(1, -1),
                    height: Val::Px(1.0),
                    ..default()
                },
                BackgroundColor(ACCENT),
            ));
            for stack in cargo.stacks() {
                spawn_cargo_row(table, font, Some(stack));
            }
            if cargo.stacks().is_empty() {
                table.spawn((
                    Node {
                        grid_column: GridPlacement::start_end(1, -1),
                        ..default()
                    },
                    Text::new("Your cargo hold is empty."),
                    font.clone(),
                ));
            }
        });
}

fn spawn_cargo_row(table: &mut ChildSpawnerCommands, font: &TextFont, stack: Option<&ItemStack>) {
    let pipe = || (Text::new("|"), font.clone(), TextColor(ACCENT));
    table.spawn(pipe());
    for column in CARGO_COLUMNS {
        let (text, color, layout) = match stack {
            Some(stack) => ((column.value)(stack), Color::WHITE, TextLayout::no_wrap()),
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
        table.spawn((Text::new(text), layout, cell_font, TextColor(color)));
        table.spawn(pipe());
    }
}

pub fn inventory_menu_input(
    keys: Res<ButtonInput<KeyCode>>,
    mut next_state: ResMut<NextState<AppState>>,
) {
    if keys.just_pressed(KeyCode::Escape) {
        next_state.set(AppState::AwaitingInput);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        components::{inventory::ItemKind, map::Position, timers::WaitTimer},
        systems::{
            input::player_input,
            map::Map,
            player::init_player,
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

    #[test]
    fn cargo_overlay_closes_cleanly_and_returns_to_gameplay_without_a_turn() {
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
            .insert_state(AppState::AwaitingInput)
            .add_systems(Startup, init_player)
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
                inventory_menu_input.run_if(in_state(AppState::InventoryMenu)),
            );
        app.update();
        let world = app.world_mut();
        let player = world
            .query_filtered::<Entity, With<Player>>()
            .single(world)
            .unwrap();
        let mut cargo = Inventory::default();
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
            let mut hidden_only = Inventory::default();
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
}
