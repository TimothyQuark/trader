use bevy::prelude::*;

use crate::{
    components::{
        inventory::Inventory,
        rendering::MouseTooltip,
        ships::{Player, ShipStats},
    },
    text::default_textstyle,
    AppState,
};

pub fn setup_inventory_menu(
    mut commands: Commands,
    assets: Res<AssetServer>,
    player: Single<(&Inventory, &ShipStats), With<Player>>,
) {
    // Hover updates pause in this state, so clear the tooltip from the last map frame.
    commands.despawn_all::<With<MouseTooltip>>();
    let (cargo, stats) = *player;
    let font = default_textstyle(assets)
        .with_font_size(16.0)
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
                        min_width: Val::Px(320.0),
                        padding: UiRect::all(Val::Px(24.0)),
                        flex_direction: FlexDirection::Column,
                        row_gap: Val::Px(10.0),
                        ..default()
                    },
                    BackgroundColor(Color::srgb(0.12, 0.14, 0.18)),
                ))
                .with_children(|panel| {
                    panel.spawn((Text::new("Ship Cargo"), font.clone().with_font_size(24.0)));
                    panel.spawn((
                        Text::new(format!(
                            "Weight: {} / {}",
                            cargo.used_weight(),
                            stats.storage
                        )),
                        font.clone(),
                    ));
                    if cargo.stacks().is_empty() {
                        panel.spawn((Text::new("Your cargo hold is empty."), font.clone()));
                    }
                    for stack in cargo.stacks() {
                        panel.spawn((
                            Text::new(format!("{} x {}", stack.kind.name(), stack.quantity)),
                            font.clone(),
                        ));
                    }
                    panel.spawn((
                        Text::new("Esc: Close"),
                        font,
                        TextColor(Color::srgb(0.68, 0.80, 0.90)),
                    ));
                });
        });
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

        for (row, weight) in [
            ("Repair Kit x 1", "Weight: 25 / 1000"),
            ("Your cargo hold is empty.", "Weight: 0 / 1000"),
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
            assert_eq!(labels.len(), 4);
            for label in ["Ship Cargo", row, weight, "Esc: Close"] {
                assert!(labels.contains(&label), "missing {label}");
            }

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
