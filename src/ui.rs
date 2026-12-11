//! HUD: спидометр, часы и подсказка управления.

use bevy::prelude::*;

use crate::car::Car;
use crate::daynight::DayCycle;

#[derive(Component)]
pub struct SpeedText;

#[derive(Component)]
pub struct ClockText;

pub fn spawn_hud(mut commands: Commands) {
    commands.spawn((
        SpeedText,
        Text::new("0 km/h"),
        TextFont::from_font_size(30.0),
        TextColor::from(Color::srgb(1.0, 1.0, 0.9)),
        Node {
            position_type: PositionType::Absolute,
            top: px(16),
            left: px(16),
            ..default()
        },
    ));
    // часы — в правом верхнем углу, формат HH:MM
    commands.spawn((
        ClockText,
        Text::new("06:00"),
        TextFont::from_font_size(30.0),
        TextColor::from(Color::srgb(1.0, 1.0, 0.9)),
        Node {
            position_type: PositionType::Absolute,
            top: px(16),
            right: px(16),
            ..default()
        },
    ));
    commands.spawn((
        Text::new("WASD/arrows - drive | Space - handbrake | R - reset | H - horn"),
        TextFont::from_font_size(18.0),
        TextColor::from(Color::srgb(0.9, 0.9, 0.9)),
        Node {
            position_type: PositionType::Absolute,
            bottom: px(16),
            left: px(16),
            ..default()
        },
    ));
}

pub fn update_hud(
    car_q: Query<&Car, With<Car>>,
    cycle: Res<DayCycle>,
    mut speed_q: Query<&mut Text, With<SpeedText>>,
    mut clock_q: Query<&mut Text, (With<ClockText>, Without<SpeedText>)>,
) {
    let speed = car_q.single().map(|c| c.speed.abs()).unwrap_or(0.0);
    let text = format!("{} km/h", (speed * 3.6).round() as i32);
    for mut t in &mut speed_q {
        *t = Text::new(text.clone());
    }

    // фаза 0.0 = полночь → часы 0..24 ч
    let hours_f = cycle.phase * 24.0;
    let hh = hours_f.floor() as u32 % 24;
    let mm = ((hours_f - hours_f.floor()) * 60.0).floor() as u32 % 60;
    let clock = format!("{:02}:{:02}", hh, mm);
    for mut t in &mut clock_q {
        *t = Text::new(clock.clone());
    }
}
