//! Игрушечный звук: луп мотора, обороты которого следуют за скоростью,
//! и велосипедный гудок на H.
//!
//! Файлы в `assets/audio/` скачаны с OpenGameArt (лицензии — `ATTRIBUTION.md`):
//! фактический формат значения не имеет, декодер выбирается по расширению.

use bevy::audio::{
    AudioSink, AudioSinkPlayback, AudioPlayer, AudioSource, PlaybackSettings, SpatialAudioSink,
    Volume,
};
use bevy::prelude::*;

use crate::car::Car;
use crate::config::*;
use crate::traffic::Traffic;

/// Маркер entity с моторным лупом: у него тот же компонент `AudioSink`, что
/// и у разовых звуков, но гонять громкостью/питчем нужно только его.
#[derive(Component)]
pub struct EngineLoop;

#[derive(Component)]
pub struct NpcEngineSlot;

/// Handles звуков. `load` ничего не читает с диска сразу — декодирование
/// произойдёт, когда рендер-поток до него доберётся.
#[derive(Resource)]
pub struct Sounds {
    engine: Handle<AudioSource>,
    horn: Handle<AudioSource>,
}

pub fn setup_audio(mut commands: Commands, asset_server: Res<AssetServer>) {
    let engine = asset_server.load("audio/engine.flac");
    let horn = asset_server.load("audio/horn.wav");
    commands.insert_resource(Sounds {
        engine: engine.clone(),
        horn,
    });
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

/// Пул «живых» моторов NPC: `NPC_AUDIO_SLOTS` пространственных лупов. Каждую
/// рамку слоты переезжают к ближайшим машинкам — дальше чем все NPC, тишина.
/// Слот сдвигает собственный `Transform`: `update_emitter_positions` в самом
/// Bevy берёт из него позицию эмиттера, руками пикселировать не нужно.
pub fn spawn_npc_audio(mut commands: Commands, sounds: Res<Sounds>) {
    for _ in 0..NPC_AUDIO_SLOTS {
        commands.spawn((
            NpcEngineSlot,
            AudioPlayer::new(sounds.engine.clone()),
            PlaybackSettings::LOOP
                .with_volume(Volume::Linear(0.0))
                .with_spatial(true),
        ));
    }
}

/// Громкость NPC-мотора: чем ближе машинка и чем сильнее жмёт газ, тем слышнее;
/// после 150 м — тишина. Стерео-панораму делает сам spatial-sink слушателя-камеры.
pub fn npc_audio(
    traffic: Res<Traffic>,
    car_q: Query<&GlobalTransform, With<Car>>,
    mut slots: Query<(&mut Transform, &mut SpatialAudioSink), With<NpcEngineSlot>>,
) {
    let Ok(pt) = car_q.single() else {
        return;
    };
    let p = pt.translation();
    let pp = Vec2::new(p.x, p.z);
    let mut near = traffic.near(pp, NPC_AUDIO_SLOTS);
    for (mut tr, mut sink) in slots.iter_mut() {
        if let Some((pos, spd)) = near.pop() {
            tr.translation = pos;
            let d = pp.distance(Vec2::new(pos.x, pos.z));
            let far = (1.0 - d / 150.0).clamp(0.0, 1.0);
            let frac = (spd / MAX_SPEED).clamp(0.0, 1.0);
            sink.set_volume(Volume::Linear(far * (0.10 + 0.22 * frac * frac)));
            sink.set_speed(0.75 + 0.65 * frac);
        } else {
            sink.set_volume(Volume::Linear(0.0));
        }
    }
}
