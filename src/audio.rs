//! Звук: мотор из записи настоящей машинки (два лупа — холостые и высокие
//! обороты, сводятся по газу), велосипедный гудок на H и синтезированный
//! «стук» при ударах.
//!
//! Файлы в `assets/audio/` — с OpenGameArt, лицензии в `ATTRIBUTION.md`
//! (мотор — CC0, гудок — CC0). Стук генерится WAV-байтами прямо в памяти.

use std::f32::consts::TAU;

use bevy::audio::{
    AudioSink, AudioSinkPlayback, AudioPlayer, AudioSource, PlaybackSettings, SpatialAudioSink,
    SpatialScale, Volume,
};
use bevy::prelude::*;

use crate::car::Car;
use crate::config::*;
use crate::traffic::Traffic;

// MARK: маркеры слоёв мотора

/// Мотор игрока: луп холостых оборотов.
#[derive(Component)]
pub struct EngineIdle;
/// Мотор игрока: луп высоких оборотов.
#[derive(Component)]
pub struct EngineHi;
/// NPC-мотор: слот холостых (пространственный).
#[derive(Component)]
pub struct NpcIdle;
/// NPC-мотор: слот высоких оборотов (пространственный).
#[derive(Component)]
pub struct NpcHi;

/// Handles звуков. `load` ничего не читает с диска сразу — декодирование
/// произойдёт, когда рендер-поток до него доберётся.
#[derive(Resource)]
pub struct Sounds {
    engine_idle: Handle<AudioSource>,
    engine_hi: Handle<AudioSource>,
    horn: Handle<AudioSource>,
    knock: Handle<AudioSource>,
}

/// Смешивание двух лупов мотора по оборотам (0..=1 доля хода педали).
/// Возвращает (громкость холостых, громкость верхов, питч тех, питч этих):
/// кроссфейд начинается после 25% газа и заканчивается к 80%, а питч слегка
/// «докручивает» лупы — так слышен подхват, а не ступенька.
#[inline]
fn rpm_blend(frac: f32) -> (f32, f32, f32, f32) {
    let x = ((frac - 0.25) / 0.55).clamp(0.0, 1.0);
    (1.0 - x, x, 1.10 + 0.15 * x, 1.0 + 0.35 * x)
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
        let thud = (TAU * 85.0 * t).sin() * (-t * 22.0).exp();
        let crack = (rng.random::<f32>() - 0.5) * 2.0 * (-t * 60.0).exp();
        let s = 0.6 * thud + 0.3 * crack;
        wav.extend_from_slice(&((s.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes());
    }
    asset_server.add(AudioSource {
        bytes: wav.into(),
    })
}

pub fn setup_audio(mut commands: Commands, asset_server: Res<AssetServer>) {
    let engine_idle = asset_server.load("audio/engine_idle.wav");
    let engine_hi = asset_server.load("audio/engine_hi.wav");
    let horn = asset_server.load("audio/horn.wav");
    let knock = knock_handle(&asset_server);
    commands.insert_resource(Sounds {
        engine_idle: engine_idle.clone(),
        engine_hi: engine_hi.clone(),
        horn,
        knock,
    });
    // два слоя игрока: холостые и верхи, сводятся системой оборотов
    commands.spawn((
        EngineIdle,
        AudioPlayer::new(engine_idle),
        PlaybackSettings::LOOP.with_volume(Volume::Linear(0.22)),
    ));
    commands.spawn((
        EngineHi,
        AudioPlayer::new(engine_hi),
        PlaybackSettings::LOOP.with_volume(Volume::Linear(0.0)),
    ));
}

/// Обороты игрока: громкость, кроссфейд слоёв и питч следуют за скоростью.
pub fn engine_audio(
    car_q: Query<&Car, With<Car>>,
    mut idles: Query<&mut AudioSink, (With<EngineIdle>, Without<EngineHi>)>,
    mut his: Query<&mut AudioSink, (With<EngineHi>, Without<EngineIdle>)>,
) {
    let Ok(car) = car_q.single() else {
        return;
    };
    let frac = (car.speed.abs() / MAX_SPEED).clamp(0.0, 1.0);
    // запись сама по себе низкочастотный гул (<80 Гц) — на ноутбучных
    // динамиках такая громкость почти не читается, поэтому кривая жирная
    let loud = 0.22 + 0.65 * frac * frac;
    let (wi, wh, pi, ph) = rpm_blend(frac);
    for mut sink in idles.iter_mut() {
        sink.set_volume(Volume::Linear(loud * wi));
        sink.set_speed(pi);
    }
    for mut sink in his.iter_mut() {
        sink.set_volume(Volume::Linear(loud * wh));
        sink.set_speed(ph);
    }
}

// MARK: NPC-моторы

/// Пул «живых» моторов NPC: по паре пространственных лупов на слот. Каждую
/// рамку слоты переезжают к ближайшим машинкам — дальше чем все NPC, тишина.
/// Слот сдвигает собственный `Transform`: `update_emitter_positions` в самом
/// Bevy берёт из него позицию эмиттера, руками пикселировать не нужно.
///
/// `Transform` обязателен: без него у sink нет GlobalTransform, Bevy не знает
/// позицию эмиттера, и наш запрос со `&mut Transform` слот просто не находит.
///
/// `SpatialScale(0.015)` — критично: затухание в rodio это 1/d² прямо по
/// координатам мира, в метрах звук глохнет уже за 10 м. С масштабом затухание
/// начинается после ~66 м, а панорама от масштаба не зависит.
pub fn spawn_npc_audio(mut commands: Commands, sounds: Res<Sounds>) {
    for _ in 0..NPC_AUDIO_SLOTS {
        commands.spawn((
            NpcIdle,
            Transform::from_xyz(0.0, -1000.0, 0.0),
            AudioPlayer::new(sounds.engine_idle.clone()),
            PlaybackSettings::LOOP
                .with_volume(Volume::Linear(0.0))
                .with_spatial(true)
                .with_spatial_scale(SpatialScale::new(0.015)),
        ));
        commands.spawn((
            NpcHi,
            Transform::from_xyz(0.0, -1000.0, 0.0),
            AudioPlayer::new(sounds.engine_hi.clone()),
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
    mut idles: Query<(&mut SpatialAudioSink, &mut Transform), (With<NpcIdle>, Without<NpcHi>)>,
    mut his: Query<(&mut SpatialAudioSink, &mut Transform), (With<NpcHi>, Without<NpcIdle>)>,
) {
    let Ok(pt) = car_q.single() else {
        return;
    };
    let p = pt.translation();
    let pp = Vec2::new(p.x, p.z);
    let near = traffic.near(pp, NPC_AUDIO_SLOTS);
    // порядок в обоих запросах = порядок спавна, склейка по индексу честная
    let mut idles_v: Vec<_> = idles.iter_mut().collect();
    let mut his_v: Vec<_> = his.iter_mut().collect();
    for i in 0..NPC_AUDIO_SLOTS {
        let (a, b) = match (idles_v.get_mut(i), his_v.get_mut(i)) {
            (Some(a), Some(b)) => (a, b),
            _ => break,
        };
        if let Some(&(pos, spd)) = near.get(i) {
            a.1.translation = pos;
            b.1.translation = pos;
            let d = pp.distance(Vec2::new(pos.x, pos.z));
            let far = (1.0 - d / 150.0).clamp(0.0, 1.0);
            let frac = (spd / MAX_SPEED).clamp(0.0, 1.0);
            let loud = far * (0.25 + 0.55 * frac * frac);
            let (wi, wh, pi, ph) = rpm_blend(frac);
            a.0.set_volume(Volume::Linear(loud * wi));
            a.0.set_speed(pi);
            b.0.set_volume(Volume::Linear(loud * wh));
            b.0.set_speed(ph);
        } else {
            a.0.set_volume(Volume::Linear(0.0));
            b.0.set_volume(Volume::Linear(0.0));
        }
    }
}

// MARK: гудок и удары

/// Гудок на H — велосипедный, потому что машинка игрушечная.
pub fn horn(keys: Res<ButtonInput<KeyCode>>, sounds: Res<Sounds>, mut commands: Commands) {
    if keys.just_pressed(KeyCode::KeyH) {
        commands.spawn((
            AudioPlayer::new(sounds.horn.clone()),
            PlaybackSettings::DESPAWN.with_volume(Volume::Linear(0.7)),
        ));
    }
}

/// «Стук» при столкновениях: у игрока — по факту касания на приличной
/// скорости, NPC между собой — по счёту взаимных толчков за кадр (только
/// вблизи игрока). Не чаще одного «тука» в 0.2 с: иначе вращение на месте
/// превратится в трещотку.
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
