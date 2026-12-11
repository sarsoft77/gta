mod audio;
mod car;
mod city;
mod config;
mod daynight;
mod traffic;
mod ui;

use bevy::prelude::*;
use bevy::window::{PresentMode, Window};

fn main() {
    App::new()
        .add_plugins(DefaultPlugins)
        // мягкая подсветка теней (нит) — иначе тени провалом в чёрный;
        // яркостью днём/ночью управляет daynight
        .insert_resource(GlobalAmbientLight {
            color: Color::srgb(0.65, 0.75, 1.0),
            brightness: 600.0,
            ..default()
        })
        .add_systems(Startup, configure_window)
        .add_systems(
            Startup,
            (
                city::spawn_city,
                (daynight::setup, daynight::init_lights).after(city::spawn_city),
                (car::spawn_car, ui::spawn_hud).after(daynight::setup),
                // трафик использует общие материалы фар игрока — только после car
                traffic::spawn_traffic.after(car::spawn_car),
                audio::setup_audio,
                audio::spawn_npc_audio.after(audio::setup_audio),
            )
                .chain(),
        )
        .add_systems(
            Update,
            (
                daynight::advance,
                daynight::pool_lights,
                traffic::drive_traffic,
                car::drive,
                car::wheel_visuals,
                car::follow_camera,
                audio::engine_audio,
                audio::npc_audio,
                audio::horn,
                audio::collision_sfx,
                ui::update_hud,
            )
                .chain(),
        )
        .run();
}

/// В 0.20 окно настраивается как компонент у window-сущности.
fn configure_window(mut windows: Query<&mut Window>) {
    let Some(mut w) = windows.iter_mut().next() else {
        return;
    };
    w.title = "LEGO GTA — игрушечная машинка".into();
    w.resolution = (1280u32, 720u32).into();
    w.present_mode = PresentMode::AutoNoVsync;
}
