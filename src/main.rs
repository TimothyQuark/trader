#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

//! Game entry point: loads startup data and registers the Bevy systems for menus and turns.

/*
By default, Rust will spawn a console for Windows applications. This conditional config will check if
the game was compiled in release mode, and if yes, will suppress the console. Otherwise,
we can still use the console window for debugging in dev and test mode. File logs are
available in both builds.
More info:
https://doc.rust-lang.org/reference/conditional-compilation.html
https://github.com/rust-lang/rust/issues/67159
https://github.com/rust-lang/rust/issues/67159#issuecomment-987882771 (possible workaround if we want output when program started in cmd)
https://stackoverflow.com/questions/39204908/how-to-check-release-debug-builds-using-cfg-in-rust
 */

use bevy::diagnostic::{FrameTimeDiagnosticsPlugin, LogDiagnosticsPlugin};
// use bevy::ecs::schedule::ReportExecutionOrderAmbiguities;
use bevy::{
    app::PanicHandlerPlugin,
    asset::io::file::FileAssetReader,
    camera::CameraUpdateSystems,
    input::common_conditions::input_just_pressed,
    log::LogPlugin,
    prelude::*,
    window::{MonitorSelection, WindowMode, WindowResized, WindowScaleFactorChanged},
};
// use bevy_inspector_egui::prelude::*;
// use bevy_inspector_egui::quick::ResourceInspectorPlugin;
// use bevy_inspector_egui::quick::WorldInspectorPlugin;

use crate::{
    catalog::{
        faction_catalog::{FactionCatalog, FACTIONS_PATH},
        item_catalog::{ItemCatalog, ITEMS_PATH},
        ship_chassis::{ShipChassisCatalog, SHIP_CHASSIS_PATH},
        spawn::{SpawnCatalog, SpawnContext, SPAWN_SHIPS_PATH, SPAWN_TABLES_PATH},
    },
    components::combat::PendingHits,
    map_builders::{build_new_map, configure_map_override},
    resources::RunProgress,
    systems::{
        ambush::spawn_due_ambush,
        camera::{fit_camera_viewport, init_camera},
        damage_system::{damage_system, delete_the_dead},
        hover_tooltip::{fit_tooltip_background, map_tooltip},
        // debugging::debug_states,
        input::{complete_wreck_search, player_input, quit_from_map},
        inventory::{inventory_menu_input, refresh_cargo_labels, setup_inventory_menu},
        main_menu::{button_system, cleanup_menu, setup_main_menu},
        map::{init_map, update_player_visibility},
        map_indexing::map_indexing,
        melee::melee_combat_system,
        pirate_ai::pirate_ai,
        player::init_player,
        ranged::{advance_projectiles, autofire_input, update_autofire},
        regen::{regen_health, regen_shields},
        terminal::{
            clear_impact_flashes, init_terminal, render_terminal, update_sidebars, GameLog,
            Terminal,
        },
        time::{increment_time, GameTime},
    },
};

pub mod catalog;
mod geometry;
mod logging;
mod spawner;
mod text;
mod utilities;

mod resources;

mod map_builders;

pub mod components;

mod systems;

/// Selects the active screen or the current phase of a gameplay turn.
#[derive(Debug, Clone, Copy, Eq, PartialEq, Hash, States, Default)]
// #[derive(Debug, Clone, Eq, PartialEq, Hash, Reflect, Resource, Default, InspectorOptions)]
// #[reflect(Resource, InspectorOptions)]
pub enum AppState {
    #[default]
    MainMenu,
    LoadGame,
    NewGame,
    NextLevel,
    AwaitingInput,
    IncrementTime,
    RunAI,
    RunCombat,
    RunDamage,
    DeleteDead,
    RunTimers,
    GameOver,
    InventoryMenu,
    DropCargo,
}

fn map_is_active(state: Res<State<AppState>>) -> bool {
    !matches!(
        state.get(),
        AppState::MainMenu | AppState::LoadGame | AppState::InventoryMenu | AppState::DropCargo
    )
}

fn register_frame_systems(app: &mut App) {
    // Draw before player input can move a ship. RunAI refreshes the index and
    // player visibility before the next frame is drawn.
    app.add_systems(
        Update,
        (
            autofire_input
                .run_if(in_state(AppState::AwaitingInput))
                .before(update_sidebars),
            update_sidebars.after(inventory_menu_input),
            map_tooltip.run_if(map_is_active),
        )
            .before(render_terminal),
    )
    .add_systems(Update, render_terminal)
    .add_systems(
        Update,
        quit_from_map
            .run_if(input_just_pressed(KeyCode::Escape))
            .run_if(map_is_active),
    )
    .add_systems(PostStartup, fit_camera_viewport.before(CameraUpdateSystems))
    .add_systems(
        PostUpdate,
        (
            fit_camera_viewport.before(CameraUpdateSystems).run_if(
                on_message::<WindowResized>.or_else(on_message::<WindowScaleFactorChanged>),
            ),
            fit_tooltip_background
                .after(bevy::sprite::update_text2d_layout)
                .before(bevy::camera::visibility::VisibilitySystems::CheckVisibility),
        ),
    )
    .add_systems(
        Update,
        player_input
            .after(render_terminal)
            .run_if(in_state(AppState::AwaitingInput)),
    );
}

fn register_menu_systems(app: &mut App) {
    app.add_systems(OnEnter(AppState::MainMenu), setup_main_menu)
        .add_systems(Update, button_system.run_if(in_state(AppState::MainMenu)))
        .add_systems(OnExit(AppState::MainMenu), cleanup_menu)
        .add_systems(OnEnter(AppState::InventoryMenu), setup_inventory_menu)
        .add_systems(OnEnter(AppState::DropCargo), setup_inventory_menu)
        .add_systems(
            Update,
            (inventory_menu_input, refresh_cargo_labels)
                .chain()
                .run_if(in_state(AppState::InventoryMenu).or_else(in_state(AppState::DropCargo))),
        );
}

fn register_turn_systems(app: &mut App) {
    app.init_resource::<PendingHits>();
    // Impacts survive intermediate AI ticks and free menu actions until the player spends a turn.
    for exited in [AppState::AwaitingInput, AppState::InventoryMenu] {
        app.add_systems(
            OnTransition {
                exited,
                entered: AppState::RunAI,
            },
            clear_impact_flashes,
        );
    }
    app.add_systems(
        OnEnter(AppState::NewGame),
        (build_new_map, map_indexing, update_player_visibility).chain(),
    )
    .add_systems(
        OnEnter(AppState::NextLevel),
        (build_new_map, map_indexing, update_player_visibility).chain(),
    )
    .add_systems(
        OnEnter(AppState::AwaitingInput),
        (map_indexing, complete_wreck_search).chain(),
    )
    .add_systems(
        OnEnter(AppState::IncrementTime),
        (increment_time, spawn_due_ambush, map_indexing).chain(),
    )
    .add_systems(
        OnEnter(AppState::RunAI),
        (
            map_indexing,
            update_player_visibility,
            pirate_ai,
            map_indexing,
        )
            .chain(),
    )
    .add_systems(
        OnEnter(AppState::RunCombat),
        (advance_projectiles, update_autofire, melee_combat_system).chain(),
    )
    .add_systems(OnEnter(AppState::RunDamage), damage_system)
    .add_systems(
        OnEnter(AppState::DeleteDead),
        (delete_the_dead, map_indexing).chain(),
    )
    .add_systems(
        OnEnter(AppState::RunTimers),
        (regen_shields, regen_health).chain(),
    );
}

fn main() -> AppExit {
    let mut app = App::new();

    // Keep Bevy's panic handler and logger first so catalog failures are logged
    // even if the window or renderer cannot be initialized.
    app.add_plugins((PanicHandlerPlugin, logging::plugin()));
    configure_map_override(&mut app);

    let asset_base = FileAssetReader::get_base_path();

    let items_path = asset_base.join(ITEMS_PATH);
    let items = match ItemCatalog::load(&items_path) {
        Ok(items) => items,
        Err(error) => {
            error!("Could not load item catalog: {error}");
            return AppExit::error();
        }
    };
    info!(path = %items_path.display(), "Loaded item catalog");

    let chassis = match ShipChassisCatalog::load(&asset_base.join(SHIP_CHASSIS_PATH)) {
        Ok(chassis) => chassis,
        Err(error) => {
            error!("Could not load ship chassis catalog: {error}");
            return AppExit::error();
        }
    };
    let factions = match FactionCatalog::load(&asset_base.join(FACTIONS_PATH)) {
        Ok(factions) => factions,
        Err(error) => {
            error!("Could not load faction catalog: {error}");
            return AppExit::error();
        }
    };
    let spawn_catalog = match SpawnCatalog::load(
        &asset_base.join(SPAWN_SHIPS_PATH),
        &asset_base.join(SPAWN_TABLES_PATH),
        SpawnContext {
            chassis: &chassis,
            items: &items,
            factions: &factions,
        },
    ) {
        Ok(catalog) => catalog,
        Err(error) => {
            error!("Could not load spawn catalog: {error}");
            return AppExit::error();
        }
    };

    // Terminal resource
    let terminal = Terminal::default();

    // App Builder.
    app.insert_resource(items)
        .insert_resource(chassis)
        .insert_resource(factions)
        .insert_resource(spawn_catalog)
        .add_plugins(
            DefaultPlugins
                .build()
                .disable::<PanicHandlerPlugin>()
                .disable::<LogPlugin>()
                .set(WindowPlugin {
                    primary_window: Some(Window {
                        title: "Space Trader".to_string(),
                        mode: WindowMode::BorderlessFullscreen(MonitorSelection::Current),
                        ..Default::default()
                    }),
                    ..default()
                }),
        )
        .add_plugins((
            // Check FPS with RUST_LOG=bevy_diagnostic=info cargo run
            FrameTimeDiagnosticsPlugin::default(),
            LogDiagnosticsPlugin::default(),
        ))
        // Resources
        .insert_resource(ClearColor(Color::BLACK)) // App bg color.
        .insert_resource(terminal)
        .insert_resource(GameTime { tick: 0 })
        .insert_resource(GameLog::default())
        .init_resource::<RunProgress>()
        .init_state::<AppState>()
        // .register_type::<AppState>() // use for ResourceInspectorPlugin
        // Startup systems
        .add_systems(PreStartup, || info!("Space Trader started!"))
        .add_systems(Startup, (init_camera, init_terminal, init_map, init_player));

    register_menu_systems(&mut app);
    register_frame_systems(&mut app);
    register_turn_systems(&mut app);
    app.run()
}

#[cfg(test)]
mod tests {
    use bevy::state::app::StatesPlugin;

    use super::*;

    #[test]
    fn escape_quits_on_the_map_but_not_in_menus() {
        for (state, should_quit) in [
            (AppState::AwaitingInput, true),
            (AppState::RunAI, true),
            (AppState::InventoryMenu, false),
            (AppState::DropCargo, false),
            (AppState::MainMenu, false),
        ] {
            let mut app = App::new();
            app.add_plugins(StatesPlugin)
                .insert_state(state)
                .init_resource::<ButtonInput<KeyCode>>()
                .add_systems(
                    Update,
                    quit_from_map
                        .run_if(input_just_pressed(KeyCode::Escape))
                        .run_if(map_is_active),
                );

            app.world_mut()
                .resource_mut::<ButtonInput<KeyCode>>()
                .press(KeyCode::Escape);
            app.update();
            assert_eq!(app.should_exit(), should_quit.then_some(AppExit::Success));
        }
    }
}
