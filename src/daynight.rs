//! Цикл «день/ночь»: солнце ходит по дуге, к закату гаснут небо и туман,
//! загораются окна и фонари. Вокруг машинки работает пул точечных светильников,
//! которые расставляются по ближайшим фонарным головкам.

use std::f32::consts::TAU;

use bevy::light::NotShadowCaster;
use bevy::prelude::*;

use crate::car::{Car, FollowCamera, Headlight, HeadLampMat, TailLampMat};
use crate::city::{
    LampGlow, LampSpots, SkyBands, SunMat, SunMesh, WindowGlow, SKY_COLS, SUN_DIR,
};
use crate::config::DAY_LENGTH;

/// Фаза суток: 0 — полночь, 0.25 — восток/рассвет, 0.5 — зенит, 0.75 — закат.
/// Солнце движется по дуге в вертикальной плоскости (ось — север/юг, ось Z).
#[derive(Resource)]
pub struct DayCycle {
    /// Нормированная фаза 0..=1.
    pub phase: f32,
    /// 0..=1: 1 — полный день, 0 — глухая ночь. Обновляется в `advance`.
    pub day: f32,
}

/// Пустой родитель, на котором крутится солнце (диск + направленный свет).
#[derive(Component)]
pub struct SunRig;

/// Маркер направленного света-солнца (настраивается из `advance`).
#[derive(Component)]
pub struct SunLight;

/// Маркер «небесного» света: светит на купол (нормали купола всегда к нему)
/// и заодно мягко заполняет тени города.
#[derive(Component)]
pub struct SkyLight;

// Два &mut DirectionalLight с разными маркерами Bevy считает пересекающимися
// (сущность формально может иметь оба), поэтому в advance свет ищется по entity.
#[derive(Resource)]
pub struct SunLightEnt(pub Entity);
/// Свет, всегда направленный на купол неба: его нормали зафиксированы «на
/// это направление», поэтому градиент неба не зависит от того, где солнце.
/// Яркостью и цветом (белый день → оранжевый закат → синяя ночь) правит advance.
/// Он же служит мягкой заполняющей подсветкой города.
#[derive(Resource)]
pub struct SkyLightEnt(pub Entity);

/// Точечный источник в пуле, который «переезжает» на ближайшую головку.
#[derive(Component)]
pub struct PoolLamp;

/// Собирает ригу солнца с диском и светом. Вызывать ПОСЛЕ `spawn_city`.
pub fn setup(
    mut commands: Commands,
    mut materials: ResMut<Assets<StandardMaterial>>,
    sun_mesh: Res<SunMesh>,
) {
    // Рига солнца: вращаем вокруг Z, диск и свет на куполе движутся вместе
    let sun_mat = materials.add(StandardMaterial {
        base_color: Color::linear_rgb(6.0, 5.0, 3.0),
        perceptual_roughness: 1.0,
        emissive: LinearRgba::new(6.0, 5.0, 3.0, 1.0),
        cull_mode: None,
        fog_enabled: false,
        ..default()
    });
    commands.insert_resource(SunMat(sun_mat.clone()));

    // Направленный свет-солнце — ребёнок риги: локальный поворот подобран так,
    // что при вращении риги вокруг Z свет всегда смотрит «на солнце».
    // Заполняющий свет живёт отдельно — он статичен.
    let sun_local = Quat::from_rotation_arc(Vec3::Z, Vec3::from_array(SUN_DIR));
    let mut sun_e = Entity::PLACEHOLDER;
    commands
        .spawn((SunRig, Transform::default()))
        .with_children(|rig| {
            // диск на радиусе 0.93 R — чуть внутри купола, чтобы не драться по глубине
            rig.spawn((
                Mesh3d(sun_mesh.0.clone()),
                MeshMaterial3d::<StandardMaterial>(sun_mat.clone()),
                NotShadowCaster,
            ));
            // insert_resource внутри with_children закрыл бы commands повторно —
            // запоминаем id и регистрируем ресурс после блока
            sun_e = rig
                .spawn((
                    SunLight,
                    DirectionalLight {
                        illuminance: 60_000.0,
                        shadow_maps_enabled: true,
                        color: Color::srgb(1.0, 0.9, 0.74),
                        ..default()
                    },
                    Transform {
                        rotation: sun_local,
                        ..default()
                    },
                ))
                .id();
        });
    commands.insert_resource(SunLightEnt(sun_e));

    // «небесный» свет: статичный, светит вдоль SUN_DIR — ровно туда, куда в
    // куполе смотрят все его нормали, поэтому небо освещено равномерно и днём,
    // и ночью; плюс это мягкая заполняющая подсветка города
    let sky_e = commands
        .spawn((
            SkyLight,
            DirectionalLight {
                illuminance: 26_000.0,
                shadow_maps_enabled: false,
                color: Color::srgb(0.8, 0.87, 1.0),
                ..default()
            },
            Transform::from_rotation(Quat::from_rotation_arc(
                Vec3::Z,
                Vec3::from_array(SUN_DIR),
            )),
        ))
        .id();
    commands.insert_resource(SkyLightEnt(sky_e));
}

/// Заряжает фазу суток на утро и расставляет нулевой пул фонарей.
pub fn init_lights(mut commands: Commands, spots: Res<LampSpots>) {
    // старт: около 9:00 по внутренней фазе (0 = полночь)
    commands.insert_resource(DayCycle {
        phase: 0.28,
        day: 1.0,
    });
    // Пуль ограничен: в 0.20 конвейер рисует ~32 света на кластер, держим запас
    let count = spots.0.len().clamp(8, 16);
    for _ in 0..count {
        commands.spawn((
            PoolLamp,
            PointLight {
                intensity: 0.0,
                range: 55.0,
                radius: 0.6,
                color: Color::srgb(1.0, 0.82, 0.55),
                ..default()
            },
            Transform::from_xyz(0.0, -50.0, 0.0),
            Visibility::default(),
        ));
    }
}

/// Продвигает фазу, крутит ригу, настраивает свет/небо/окна/туман.
pub fn advance(
    time: Res<Time>,
    mut cycle: ResMut<DayCycle>,
    mut rig: Query<&mut Transform, With<SunRig>>,
    mut lights: Query<&mut DirectionalLight, Or<(With<SunLight>, With<SkyLight>)>>,
    sun_ent: Res<SunLightEnt>,
    sky_ent: Res<SkyLightEnt>,
    mut ambient: ResMut<GlobalAmbientLight>,
    mut fog: Query<&mut DistanceFog, With<FollowCamera>>,
    mut head_q: Query<&mut SpotLight, With<Headlight>>,
    mut mats: ResMut<Assets<StandardMaterial>>,
    bands: Res<SkyBands>,
    windows: Res<WindowGlow>,
    lamps: Res<LampGlow>,
    head_lamp: Res<HeadLampMat>,
    tail_lamp: Res<TailLampMat>,
) {
    cycle.phase = (cycle.phase + time.delta_secs() / DAY_LENGTH) % 1.0;
    let ph = cycle.phase;

    // Угол дуги: ph=0.25 — восход на востоке, 0.5 — зенит, 0.75 — закат.
    // Вращаем вектор на солнце d0 вокруг оси Z (север-юг): при +θ конец
    // поднимается от востока к зениту и уходит за горизонт на западе.
    let theta = (ph - 0.25) * TAU;
    let d0 = Vec3::from_array(SUN_DIR);
    let sun_dir = Quat::from_rotation_z(theta) * d0;

    // высота солнца -1..=1; сглаживаем в «дневной» коэффициент (кубический)
    let h = sun_dir.y;
    let day = smoothstep(-0.08, 0.18, h);
    cycle.day = day;

    // рига крутится вокруг Z; свет-ребёнок наследует поворот и всегда смотрит
    // «на солнце» — локальный крен задан один раз в setup
    if let Ok(mut t) = rig.single_mut() {
        t.rotation = Quat::from_rotation_z(theta);
    }
    // солнце-свет (entity из setup) и заполняющий: яркость и цвет зависят от дня
    if let Ok(mut dl) = lights.get_mut(sun_ent.0) {
        dl.illuminance = 1500.0 + 62_000.0 * day;
        dl.color = Color::linear_rgb(1.0, 0.78 + 0.12 * day, 0.55 + 0.19 * day);
    }
    // «небесный» свет: ночь — тусклая лунная синь, закат — оранжевый, день —
    // почти белый; он же держит небо читаемым, когда солнце ушло за горизонт
    if let Ok(mut sl) = lights.get_mut(sky_ent.0) {
        let c = if day < 0.55 {
            // 0 → лунно-синий, 0.55 → закатно-оранжевый
            let t = day / 0.55;
            lerp3(0.32, 0.48, 0.85, 1.0, 0.62, 0.36, t)
        } else {
            // дальше — к почти белому дневному
            let t = (day - 0.55) / 0.45;
            lerp3(1.0, 0.62, 0.36, 0.98, 0.92, 0.85, t)
        };
        sl.color = Color::linear_rgb(c.0, c.1, c.2);
        sl.illuminance = 2_500.0 + 28_000.0 * day;
    }

    // фары: включаются во мгле, гаснут к утру. Спот концентрирует поток в узкий
    // конус, но «дневная» экспозиция камеры всё равно ест яркость — нужен миллион
    let night = 1.0 - day;
    let li = 3_200_000.0 * night;
    for mut sp in head_q.iter_mut() {
        sp.intensity = li;
    }

    // эмбиент: днём мягкая синь, ночью тусклый холодный свет «луны»
    ambient.color = Color::linear_rgb(0.35 + 0.30 * day, 0.45 + 0.30 * day, 0.75 + 0.25 * day);
    ambient.brightness = 18.0 + 640.0 * day;

    // туман днём светлый, ночью тёмно-синий
    if let Ok(mut f) = fog.single_mut() {
        f.color = Color::linear_rgb(
            0.05 + 0.71 * day,
            0.07 + 0.77 * day,
            0.13 + 0.79 * day,
        );
    }

    // окна и фонари: тёплое свечение нарастает вечером
    let glow = 1.0 - day;
    if let Some(mut w) = mats.get_mut(&windows.0) {
        w.emissive = LinearRgba::new(0.62 * glow, 0.42 * glow, 0.20 * glow, 1.0);
    }
    if let Some(mut l) = mats.get_mut(&lamps.0) {
        l.emissive = LinearRgba::new(4.5 * glow, 3.4 * glow, 1.8 * glow, 1.0);
    }
    // небо: полосы светятся сами по себе — днём на полную, ночью гаснут
    // до тёмной «лунной» синевы (2% яркости)
    let k = 0.02 + 0.98 * day;
    for (i, h) in bands.0.iter().enumerate() {
        if let Some(mut s) = mats.get_mut(h) {
            let c = SKY_COLS[i];
            s.emissive = LinearRgba::new(c[0] * k, c[1] * k, c[2] * k, 1.0);
        }
    }
    // «стёкла» фар разгораются вместе с прожекторами, задние фонари — красным
    if let Some(mut h) = mats.get_mut(&head_lamp.0) {
        h.emissive = LinearRgba::new(2.4 * glow, 2.25 * glow, 2.0 * glow, 1.0);
    }
    if let Some(mut t) = mats.get_mut(&tail_lamp.0) {
        t.emissive = LinearRgba::new(3.2 * glow, 0.12 * glow, 0.10 * glow, 1.0);
    }
}

/// Лог-линейная интерполяция RGB-трёек.
fn lerp3(r0: f32, g0: f32, b0: f32, r1: f32, g1: f32, b1: f32, t: f32) -> (f32, f32, f32) {
    let t = t.clamp(0.0, 1.0);
    (
        r0 + (r1 - r0) * t,
        g0 + (g1 - g0) * t,
        b0 + (b1 - b0) * t,
    )
}

/// Держит точечные фонари включёнными вечером, расставляя их по ближайшим к
/// машинке головкам (ночью видно пятна света на дороге и тротуаре).
pub fn pool_lights(
    cycle: Res<DayCycle>,
    spots: Res<LampSpots>,
    car_q: Query<&GlobalTransform, With<Car>>,
    mut lamps_q: Query<(&mut Transform, &mut PointLight), With<PoolLamp>>,
) {
    let night = 1.0 - cycle.day;
    let Some(car_tr) = car_q.iter().next() else {
        return;
    };
    let pos = car_tr.translation();

    // ближайшая головка к машинке — на неё ставим самый сильный свет
    let mut best: Vec<(f32, usize)> = spots
        .0
        .iter()
        .enumerate()
        .map(|(i, s)| (s.distance_squared(pos), i))
        .collect();
    best.sort_by(|a, b| a.0.total_cmp(&b.0));

    let mut it = best.into_iter();
    for (mut t, mut pl) in lamps_q.iter_mut() {
        if let Some((d2, idx)) = it.next() {
            // приглушаем свет вдали, но держим у машины ярким: при «дневной»
            // экспозиции камеры фонарь должен давать на асфальте ~тысячи люкс
            let near = 1.0 - (d2.sqrt() / 110.0).clamp(0.0, 1.0);
            let k = (near * near * 1.6 + 0.35) * night;
            pl.intensity = 9_000_000.0 * k;
            t.translation = spots.0[idx];
        } else {
            pl.intensity = 0.0;
        }
    }
}

/// Кадровое Гладкое сглаживание Эрмита: 0 при x<=a, 1 при x>=b.
fn smoothstep(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}
