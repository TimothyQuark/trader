//! Builds the startup menu, handles its buttons, and removes it when leaving the screen.

use bevy::{picking::hover::Hovered, prelude::*, ui::Pressed, ui_widgets::Button};

use crate::AppState;

// Marker component for menu entities
#[derive(Component)]
pub struct MainMenuUI;

// Marker for the new game button
#[derive(Component)]
pub struct NewGameButton;

// Marker for the quit button
#[derive(Component)]
pub struct QuitButton;

/// Creates the title screen and buttons
pub fn setup_main_menu(mut commands: Commands) {
    // Root node for the menu
    commands
        .spawn((
            Node {
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                align_items: AlignItems::Center,
                justify_content: JustifyContent::Center,
                flex_direction: FlexDirection::Column,
                ..default()
            },
            BackgroundColor(Color::srgb(0.15, 0.15, 0.15)),
            MainMenuUI,
        ))
        .with_children(|parent| {
            // Title
            parent.spawn((
                Text::new("TRADER"),
                TextFont {
                    font_size: FontSize::Px(80.0),
                    ..default()
                },
                TextColor(Color::srgb(0.9, 0.9, 0.9)),
                Node {
                    margin: UiRect::all(Val::Px(50.0)),
                    ..default()
                },
            ));

            // New Game Button
            parent
                .spawn((
                    Button,
                    Hovered::default(),
                    Node {
                        width: Val::Px(200.0),
                        height: Val::Px(65.0),
                        justify_content: JustifyContent::Center,
                        align_items: AlignItems::Center,
                        margin: UiRect::bottom(Val::Px(20.0)),
                        ..default()
                    },
                    BackgroundColor(Color::srgb(0.25, 0.25, 0.25)),
                    NewGameButton,
                ))
                .with_children(|parent| {
                    parent.spawn((
                        Text::new("New Game"),
                        TextFont {
                            font_size: FontSize::Px(32.0),
                            ..default()
                        },
                        TextColor(Color::srgb(0.9, 0.9, 0.9)),
                    ));
                });

            // Quit Button
            parent
                .spawn((
                    Button,
                    Hovered::default(),
                    Node {
                        width: Val::Px(200.0),
                        height: Val::Px(65.0),
                        justify_content: JustifyContent::Center,
                        align_items: AlignItems::Center,
                        ..default()
                    },
                    BackgroundColor(Color::srgb(0.25, 0.25, 0.25)),
                    QuitButton,
                ))
                .with_children(|parent| {
                    parent.spawn((
                        Text::new("Quit"),
                        TextFont {
                            font_size: FontSize::Px(32.0),
                            ..default()
                        },
                        TextColor(Color::srgb(0.9, 0.9, 0.9)),
                    ));
                });
        });
}

/// Updates button colors and responds to new presses by starting a game or exiting.
pub fn button_system(
    mut new_game_query: Query<
        (&Hovered, Has<Pressed>, &mut BackgroundColor),
        (With<NewGameButton>, Without<QuitButton>),
    >,
    mut quit_query: Query<
        (&Hovered, Has<Pressed>, &mut BackgroundColor),
        (With<QuitButton>, Without<NewGameButton>),
    >,
    new_game_pressed: Query<(), (With<NewGameButton>, Added<Pressed>)>,
    quit_pressed: Query<(), (With<QuitButton>, Added<Pressed>)>,
    mut next_state: ResMut<NextState<AppState>>,
    mut exit: MessageWriter<AppExit>,
) {
    // Handle New Game button
    for (hovered, pressed, mut color) in &mut new_game_query {
        match (hovered.get(), pressed) {
            (_, true) => {
                color.0 = Color::srgb(0.35, 0.75, 0.35);
            }
            (true, false) => {
                color.0 = Color::srgb(0.35, 0.35, 0.35);
            }
            (false, false) => {
                color.0 = Color::srgb(0.25, 0.25, 0.25);
            }
        }
    }
    if !new_game_pressed.is_empty() {
        next_state.set(AppState::NewGame);
    }

    // Handle Quit button
    for (hovered, pressed, mut color) in &mut quit_query {
        match (hovered.get(), pressed) {
            (_, true) => {
                color.0 = Color::srgb(0.75, 0.35, 0.35);
            }
            (true, false) => {
                color.0 = Color::srgb(0.35, 0.35, 0.35);
            }
            (false, false) => {
                color.0 = Color::srgb(0.25, 0.25, 0.25);
            }
        }
    }
    if !quit_pressed.is_empty() {
        exit.write(AppExit::Success);
    }
}

/// Despawns the menu roots and their children when leaving the main menu.
pub fn cleanup_menu(mut commands: Commands, menu_query: Query<Entity, With<MainMenuUI>>) {
    for entity in menu_query.iter() {
        commands.entity(entity).despawn_children();
        commands.entity(entity).despawn();
    }
}
