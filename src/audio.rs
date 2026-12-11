//! Игрушечный звук: луп мотора, обороты которого следуют за скоростью,
//! и велосипедный гудок на H.
//!
//! Файлы в `assets/audio/` скачаны с OpenGameArt (лицензии — `ATTRIBUTION.md`):
//! фактический формат значения не имеет, декодер выбирается по расширению.

use bevy::audio::{
    AudioSink, AudioSinkPlayback, AudioPlayer, AudioSource, PlaybackSettings, SpatialAudioSink,
    SpatialScale, Volume,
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
    knock: Handle<AudioSource>,
}

/// Синтез игрушечного «тука»: короткий низкочастотный гулковый удар плюс
/// шумовой треск. Генерим WAV прямо в памяти — ассет не нужен.
fn knock_handle(asset_server: &Res<AssetServer>) -> Handle<AudioSource> {
    use rand::prelude::*;
    const SR: usize = 22050;
    const N: usize = 4410; // 0.2 с
    let mut rng = StdRng::seed_from_u64(7);
    let mut wav: Vec<u8> = Vec::new();
    let data_len = (N * 2) as u32;
    // RIFF/WAVE заголовок, PCM 16-bit mono 22050 Hz
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + data_len).to_le_bytes());
    wav.extend_from_slice(b"WAVE");
    wav.extend_from_slice(b"fmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes()); // PCM
    wav.extend_from_slice(&1u16.to_le_bytes()); // mono
    wav.extend_from_slice(&(SR as u32).to_le_bytes());
    wav.extend_from_slice(&(SR as u32 * 2).to_le_bytes()); // байтрейт
    wav.extend_from_slice(&2u16.to_le_bytes()); // block align
    wav.extend_from_slice(&16u16.to_le_bytes()); // бит на отсчёт
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data_len.to_le_bytes());
    for n in 0..N {
        let t = n as f32 / SR as f32;
        // гулкая «мембрана» на 85 Гц плюс треск-шум, оба быстро затухают
        let thud = (std::f32::consts::TAU * 85.0 * t).sin() * (-t * 22.0).exp();
        let crack = (rng.random::<f32>() - 0.5) * 2.0 * (-t * 60.0).exp();
        let s = 0.6 * thud + 0.3 * crack;
        wav.extend_from_slice(&((s.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes());
    }
    asset_server.add(AudioSource {
        bytes: wav.into(),
    })
}

pub fn setup_audio(mut commands: Commands, asset_server: Res<AssetServer>) {
    let engine = asset_server.load("audio/engine.flac");
    let horn = asset_server.load("audio/horn.wav");
    let knock = knock_handle(&asset_server);
    commands.insert_resource(Sounds {
        engine: engine.clone(),
        horn,
        knock,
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
///
/// `SpatialScale(0.015)` — критично: затухание в rodio это 1/d² прямо по
/// координатам мира, в метрах звук глохнет уже за 10 м. С масштабированием
/// затухание начинается после ~66 м, а панорама слева/справа от масштаба
/// не зависит и работает на любых дистанциях.
pub fn spawn_npc_audio(mut commands: Commands, sounds: Res<Sounds>) {
    for _ in 0..NPC_AUDIO_SLOTS {
        commands.spawn((
            NpcEngineSlot,
            // Transform обязателен: без него у sink нет GlobalTransform,
            // Bevy не знает позицию эмиттера, и наш запрос к слотам не срабатывает
            Transform::from_xyz(0.0, -1000.0, 0.0),
            AudioPlayer::new(sounds.engine.clone()),
            PlaybackSettings::LOOP
                .with_volume(Volume::Linear(0.0))
                .with_spatial(true)
                .with_spatial_scale(SpatialScale::new(0.015)),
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
            sink.set_volume(Volume::Linear(far * (0.12 + 0.30 * frac * frac)));
            sink.set_speed(0.75 + 0.65 * frac);
        } else {
            sink.set_volume(Volume::Linear(0.0));
        }
    }
}

/// «Стук» при столкновениях: у игрока — по факту касания на приличной
/// скорости, NPC между собой — по счёте взаимных толчков за кадр.
/// Не чаще одного «тука» в 0.2 с: иначе вращение на месте превратится в трещотку.
pub fn collision_sfx(
    sounds: Res<Sounds>,
    car_q: Query<&Car, With<Car>>,
    mut traffic: ResMut<Traffic>,
    mut commands: Commands,
    time: Res<Time>,
    mut cooldown: Local<f32>,
) {
    *cooldown -= time.delta_secs();
    let mut impact = std::mem::take(&mut traffic.bumps);
    if let Ok(car) = car_q.single() {
        // drive() уже погасил скорость в 0.35 раза: считаем исходный удар,
        // и тише 25 км/ч «тука» не будет — трение о стену не должен щёлкать
        let hit = car.speed.abs() / 0.35;
        if car.bumped && hit > 7.0 {
            impact = impact.max((hit / 22.0).clamp(0.35, 1.0));
        }
    }
    if impact > 0.05 && *cooldown <= 0.0 {
        *cooldown = 0.2;
        commands.spawn((
            AudioPlayer::new(sounds.knock.clone()),
            PlaybackSettings::DESPAWN.with_volume(Volume::Linear(0.55 * impact.min(1.0))),
        ));
    }
}
