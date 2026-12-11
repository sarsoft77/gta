//! Игрушечный звук: луп мотора, обороты которого следуют за скоростью,
//! и велосипедный гудок на H.
//!
//! Файлы в `assets/audio/` скачаны с OpenGameArt (лицензии — `ATTRIBUTION.md`):
//! фактический формат значения не имеет, декодер выбирается по расширению.

use bevy::audio::{AudioSink, AudioSinkPlayback, AudioPlayer, AudioSource, PlaybackSettings, Volume};
use bevy::prelude::*;

use crate::car::Car;
use crate::config::*;

/// Маркер entity с моторным лупом: у него тот же компонент `AudioSink`, что
/// и у разовых звуков, но гонять громкостью/питчем нужно только его.
#[derive(Component)]
pub struct EngineLoop;

/// Handles звуков. `load` ничего не читает с диска сразу — декодирование
/// произойдёт, когда рендер-поток до него доберётся.
#[derive(Resource)]
pub struct Sounds {
    horn: Handle<AudioSource>,
}

pub fn setup_audio(mut commands: Commands, asset_server: Res<AssetServer>) {
    let engine = asset_server.load("audio/engine.flac");
    let horn = asset_server.load("audio/horn.wav");
    commands.insert_resource(Sounds { horn });
    commands.spawn((
        EngineLoop,
        AudioPlayer::new(engine),
        // стартуем почти тихо: система оборотов подтянет громкость в первый же кадр
        PlaybackSettings::LOOP
            .with_volume(Volume::Linear(0.10))
            .with_speed(0.75),
    ));
}

/// Обороты: громкость и питч лупа следуют за скоростью машинки.
pub fn engine_audio(car_q: Query<&Car, With<Car>>, mut sinks: Query<&mut AudioSink, With<EngineLoop>>) {
    let Ok(car) = car_q.single() else {
        return;
    };
    let frac = (car.speed.abs() / MAX_SPEED).clamp(0.0, 1.0);
    // нелинейно: на холостых почти шёпот, на полном газу — визг игрушечного мотора
    let curve = frac * frac;
    for mut sink in sinks.iter_mut() {
        sink.set_volume(Volume::Linear(0.08 + 0.42 * curve));
        sink.set_speed(0.75 + 0.65 * frac);
    }
}

/// Гудок на H — велосипедный, потому что машинка игрушечная.
pub fn horn(keys: Res<ButtonInput<KeyCode>>, sounds: Res<Sounds>, mut commands: Commands) {
    if keys.just_pressed(KeyCode::KeyH) {
        commands.spawn((
            AudioPlayer::new(sounds.horn.clone()),
            PlaybackSettings::DESPAWN.with_volume(Volume::Linear(0.55)),
        ));
    }
}
