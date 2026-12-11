//! Машинка: аркадная физика, коллизии по сетке кварталов, визуал колёс,
//! chase-камера и солнце.

use std::f32::consts::FRAC_PI_2;

use bevy::camera::{Exposure, PhysicalCameraParameters};
use bevy::prelude::*;

use crate::city::{self, CityGrid};
use crate::config::*;
use crate::traffic::Npc;

/// Состояние машинки (аркадное: курс + поступательная скорость).
#[derive(Component)]
pub struct Car {
    pub heading: f32,
    pub speed: f32,
    /// Накопленный угол прокрутки колёс, рад.
    pub roll: f32,
    /// Целевой визуальный угол руля, -1..=1 (доля хода).
    pub steer: f32,
    /// Сглаженный визуальный угол передних колёс, рад.
    pub steer_vis: f32,
    /// В этом кадре был удар (здание или NPC) — аудио играет «стук».
    pub bumped: bool,
}

#[derive(Component)]
pub struct FrontPivot;

#[derive(Component)]
pub struct Wheel;

#[derive(Component)]
pub struct FollowCamera;

/// Маркер фары-прожектора: ночью daynight включает их яркость.
#[derive(Component)]
pub struct Headlight;

/// Материалы «лампочек» машины: ночью daynight даёт им тёплое свечение.
#[derive(Resource)]
pub struct HeadLampMat(pub Handle<StandardMaterial>);
#[derive(Resource)]
pub struct TailLampMat(pub Handle<StandardMaterial>);

/// Точка респауна: позиция + курс.
#[derive(Resource)]
pub struct CarSpawn {
    pub pos: Vec3,
    pub heading: f32,
}

pub fn spawn_car(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    grid: Res<CityGrid>,
) {
    let (pos, heading) = grid.spawn_spot();
    let pos = pos + Vec3::Y * ROAD_TOP; // ставим машинку на верх дороги
    commands.insert_resource(CarSpawn { pos, heading });

    // солнце и заполняющий свет живут в daynight.rs — они ходят по небу

    // камера от машины + фотозатвор как «солнечная шестнадцатая», но
    // на ступень светлее: f/11, 1/125, ISO 100
    commands.spawn((
        Camera3d::default(),
        FollowCamera,
        // слушатель пространственного звука — «уши» NPC-моторов панорамятся
        // относительно этой камеры (шаг 4 м — ширина игрушечной головки).
        // Уши расставлены «наоборот» специально: rodio 0.22 в spatial-панораме
        // путает каналы (эмиттер слева делает громче ПРАВЫЙ канал — смотри
        // source/spatial.rs, left_diff_modifier), зеркальный слушатель это лечит
        SpatialListener {
            left_ear_offset: Vec3::X * 2.0,
            right_ear_offset: Vec3::X * -2.0,
        },
        Exposure::from_physical_camera(PhysicalCameraParameters {
            aperture_f_stops: 11.0,
            shutter_speed_s: 1.0 / 125.0,
            sensitivity_iso: 100.0,
            sensor_height: 0.024,
        }),
        // лёгкая летняя дымка: дальние районы растворяются в небе, край
        // гигантского города не мозолит глаз и не режет детализацию
        DistanceFog {
            color: Color::srgb(0.76, 0.84, 0.92),
            directional_light_color: Color::srgb(1.0, 0.94, 0.82),
            directional_light_exponent: 12.0,
            falloff: FogFalloff::from_visibility(2200.0),
        },
        Transform::from_xyz(pos.x - 11.5, 6.0, pos.z)
            .looking_at(pos + Vec3::Y * 1.4 + Vec3::X * 3.0, Vec3::Y),
    ));

    // машинка: корень — точка на земле, дальше кузов и колёса-дочки
    let wheel = city::wheel_mesh(&mut meshes);
    // материал колеса белый: чёрная покрышка и серый хаб рисуются вершинными цветами
    let wheel_mat = materials.add(StandardMaterial {
        base_color: Color::WHITE,
        perceptual_roughness: 0.8,
        ..default()
    });
    let red = materials.add(StandardMaterial {
        base_color: Color::srgb(0.75, 0.09, 0.10),
        perceptual_roughness: 0.45,
        ..default()
    });
    let glass = materials.add(StandardMaterial {
        base_color: Color::srgb(0.05, 0.08, 0.12),
        perceptual_roughness: 0.12,
        ..default()
    });
    // «спорткар»: жёлтый кузов, чёрный пластик аэродинамики, белые фары
    let yellow = materials.add(StandardMaterial {
        base_color: Color::srgb(0.93, 0.73, 0.05),
        perceptual_roughness: 0.32,
        ..default()
    });
    let black = materials.add(StandardMaterial {
        base_color: Color::srgb(0.05, 0.05, 0.06),
        perceptual_roughness: 0.45,
        ..default()
    });
    let lamp = materials.add(StandardMaterial {
        base_color: Color::srgb(0.9, 0.9, 0.85),
        perceptual_roughness: 0.2,
        ..default()
    });
    // ночью daynight добавит свечения «стёклам» фар и задним фонарям
    commands.insert_resource(HeadLampMat(lamp.clone()));
    commands.insert_resource(TailLampMat(red.clone()));

    commands
        .spawn((
            Car {
                heading,
                speed: 0.0,
                roll: 0.0,
                steer: 0.0,
                steer_vis: 0.0,
                bumped: false,
            },
            Transform::from_translation(pos).with_rotation(Quat::from_rotation_y(heading)),
            Visibility::default(),
        ))
        .with_children(|body| {
            // «спорткар»: длинный нос, смещённая назад кабина, антикрыло
            // нижняя часть кузова — низкий широкий «блин»
            body.spawn((
                Mesh3d(meshes.add(Cuboid::new(3.6, 0.6, 1.7))),
                MeshMaterial3d::<StandardMaterial>(yellow.clone()),
                Transform::from_xyz(0.0, 0.52, 0.0),
            ));
            // клиновидный капот
            body.spawn((
                Mesh3d(meshes.add(Cuboid::new(1.9, 0.36, 1.6))),
                MeshMaterial3d::<StandardMaterial>(yellow.clone()),
                Transform::from_xyz(0.85, 1.0, 0.0),
            ));
            // «задняя палуба» под антикрылом
            body.spawn((
                Mesh3d(meshes.add(Cuboid::new(1.3, 0.34, 1.64))),
                MeshMaterial3d::<StandardMaterial>(yellow.clone()),
                Transform::from_xyz(-1.35, 0.99, 0.0),
            ));
            // кабина-«стекляшка», смещена назад как у купе
            body.spawn((
                Mesh3d(meshes.add(Cuboid::new(1.15, 0.6, 1.42))),
                MeshMaterial3d::<StandardMaterial>(glass.clone()),
                Transform::from_xyz(-0.25, 1.47, 0.0),
            ));
            // решётка радиатора
            body.spawn((
                Mesh3d(meshes.add(Cuboid::new(0.12, 0.34, 1.3))),
                MeshMaterial3d::<StandardMaterial>(black.clone()),
                Transform::from_xyz(1.81, 0.46, 0.0),
            ));
            // фары: пластик-«стекло» + прожектор, который ночью зажигает daynight
            for z in [-0.66, 0.66] {
                body.spawn((
                    Mesh3d(meshes.add(Cuboid::new(0.12, 0.16, 0.36))),
                    MeshMaterial3d::<StandardMaterial>(lamp.clone()),
                    Transform::from_xyz(1.81, 0.8, z),
                ));
                body.spawn((
                    Headlight,
                    SpotLight {
                        intensity: 0.0, // ночь: daynight поднимает до ~2 млн лм
                        range: 85.0,
                        radius: 0.25,
                        color: Color::srgb(1.0, 0.95, 0.82),
                        inner_angle: 12f32.to_radians(),
                        outer_angle: 34f32.to_radians(),
                        ..default()
                    },
                    // SpotLight светит вдоль локального -Z; -90° по Y разворачивает
                    // луч вперёд машины (+X) — и чуть вниз, чтобы светить на асфальт
                    Transform::from_xyz(1.9, 0.8, z)
                        .with_rotation(Quat::from_rotation_y(-FRAC_PI_2)
                            * Quat::from_rotation_x(-0.14)),
                ));
            }
            // воздухозаборники на капоте
            for z in [-0.38, 0.38] {
                body.spawn((
                    Mesh3d(meshes.add(Cuboid::new(0.32, 0.06, 0.28))),
                    MeshMaterial3d::<StandardMaterial>(black.clone()),
                    Transform::from_xyz(1.15, 1.19, z),
                ));
            }
            // пороки — тёмные юбки вдоль бортов
            for z in [-0.86, 0.86] {
                body.spawn((
                    Mesh3d(meshes.add(Cuboid::new(3.3, 0.16, 0.12))),
                    MeshMaterial3d::<StandardMaterial>(black.clone()),
                    Transform::from_xyz(0.0, 0.3, z),
                ));
            }
            // «боковые стёкла» по бортам кабины
            for z in [-0.79, 0.79] {
                body.spawn((
                    Mesh3d(meshes.add(Cuboid::new(1.0, 0.44, 0.05))),
                    MeshMaterial3d::<StandardMaterial>(glass.clone()),
                    Transform::from_xyz(-0.25, 1.4, z),
                ));
            }
            // задние фонари
            for z in [-0.6, 0.6] {
                body.spawn((
                    Mesh3d(meshes.add(Cuboid::new(0.1, 0.16, 0.46))),
                    MeshMaterial3d::<StandardMaterial>(red.clone()),
                    Transform::from_xyz(-1.81, 0.74, z),
                ));
            }
            // антикрыло: стойки + полка
            for z in [-0.6, 0.6] {
                body.spawn((
                    Mesh3d(meshes.add(Cuboid::new(0.12, 0.34, 0.12))),
                    MeshMaterial3d::<StandardMaterial>(black.clone()),
                    Transform::from_xyz(-1.7, 1.32, z),
                ));
            }
            body.spawn((
                Mesh3d(meshes.add(Cuboid::new(0.5, 0.08, 1.62))),
                MeshMaterial3d::<StandardMaterial>(black),
                Transform::from_xyz(-1.72, 1.52, 0.0),
            ));
            // колёса: пивот-руль + катящееся колесо
            // z = ±1.05: широкий «легаспи»-стайл, внутренний край (0.85) по грани кузова
            for (x, z, front) in [(1.15, 1.05, true), (1.15, -1.05, true), (-1.15, 1.05, false), (-1.15, -1.05, false)] {
                let mut pivot_cmds = body.spawn((
                    Transform::from_xyz(x, WHEEL_R, z),
                    Visibility::default(),
                ));
                if front {
                    pivot_cmds.insert(FrontPivot);
                }
                pivot_cmds.with_children(|pivot| {
                    pivot.spawn((
                        Wheel,
                        Mesh3d(wheel.clone()),
                        MeshMaterial3d::<StandardMaterial>(wheel_mat.clone()),
                        Transform {
                            rotation: Quat::from_rotation_x(FRAC_PI_2),
                            ..default()
                        },
                    ));
                });
            }
        });
}

fn cell_rect(i: i32, j: i32) -> Rect {
    let (x, z) = crate::city::cell_origin(i, j);
    Rect::new(x, z, x + CELL, z + CELL)
}

pub fn drive(
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    grid: Res<CityGrid>,
    spawn: Res<CarSpawn>,
    npcs: Query<&GlobalTransform, With<Npc>>,
    mut car_q: Query<(&mut Car, &mut Transform), With<Car>>,
) {
    let dt = time.delta_secs().min(0.05);
    let Some((mut car, mut tr)) = car_q.iter_mut().next() else {
        return;
    };

    // сброс
    if keys.just_pressed(KeyCode::KeyR) {
        tr.translation = spawn.pos;
        car.heading = spawn.heading;
        car.speed = 0.0;
        car.roll = 0.0;
    }

    let up = keys.pressed(KeyCode::KeyW) || keys.pressed(KeyCode::ArrowUp);
    let down = keys.pressed(KeyCode::KeyS) || keys.pressed(KeyCode::ArrowDown);
    let left = keys.pressed(KeyCode::KeyA) || keys.pressed(KeyCode::ArrowLeft);
    let right = keys.pressed(KeyCode::KeyD) || keys.pressed(KeyCode::ArrowRight);
    let handbrake = keys.pressed(KeyCode::Space);

    // поступь: газ / тормоз-реверс / накат / ручник
    if up {
        car.speed += if car.speed < 0.0 { BRAKE } else { ACCEL } * dt;
    } else if down {
        car.speed -= if car.speed > 0.0 { BRAKE } else { ACCEL * 0.5 } * dt;
    }
    car.speed -= car.speed * DRAG * dt;
    if handbrake {
        car.speed -= car.speed * 4.5 * dt;
    }
    car.speed = car.speed.clamp(-MAX_REVERSE, MAX_SPEED);

    // руль: эффективность растёт со скоростью, направление зависит от хода
    let steer_in = left as i8 - right as i8;
    car.steer = steer_in as f32;
    // визуальный угол подтягивается к целевому, а не прыгает
    let target = steer_in as f32 * VISUAL_STEER;
    car.steer_vis += (target - car.steer_vis) * (STEER_SMOOTH * dt).min(1.0);
    if steer_in != 0 {
        let grip = (car.speed.abs() / 6.0).min(1.0);
        let dir = if car.speed >= 0.0 { 1.0 } else { -1.0 };
        car.heading += steer_in as f32 * STEER_RATE * grip * dir * dt;
    }

    // при ходе вперёд (+X) колесо катится вокруг -Z (плечо вниз -Y)
    car.roll -= car.speed * dt / WHEEL_R;

    // движение + скольжение вдоль стен (город — регулярная сетка, поэтому
    // коллизии — это проверка нескольких соседних ячеек)
    let rot = Quat::from_rotation_y(car.heading);
    let fwd = rot * Vec3::X;
    let old = tr.translation;
    let mut p = tr.translation + fwd * car.speed * dt;
    p.y = ROAD_TOP;
    let flat = Vec2::new(p.x, p.z);
    let mut crashed = false;

    let (ci, cj) = CityGrid::cell_of(flat);
    for di in -1..=1 {
        for dj in -1..=1 {
            let (ni, nj) = (ci + di, cj + dj);
            if !grid.is_blocked(ni, nj) {
                continue;
            }
            let rect = cell_rect(ni, nj);
            let (ex, ez) = (rect.min.x, rect.min.y);
            let (hx, hz) = (rect.max.x, rect.max.y);
            let closest = Vec2::new(p.x.clamp(ex, hx), p.z.clamp(ez, hz));
            let d = Vec2::new(p.x - closest.x, p.z - closest.y);
            let d2 = d.length_squared();
            if d2 < CAR_RADIUS * CAR_RADIUS {
                if d2 > 1.0e-4 {
                    let dist = d2.sqrt();
                    // выталкивание вдоль нормали кратчайшего сближения
                    p.x = closest.x + d.x / dist * CAR_RADIUS;
                    p.z = closest.y + d.y / dist * CAR_RADIUS;
                } else {
                    // вписались центром в клетку — просто откат к предыдущей позиции
                    p.x = old.x;
                    p.z = old.z;
                }
                crashed = true;
            }
        }
    }

    // столкновения с NPC-машинками (круги). NPC тормозят сами, здесь лишь
    // выталкиваем игрока и гасим скорость при касании
    for nt in npcs.iter() {
        let q = nt.translation();
        let dx = p.x - q.x;
        let dz = p.z - q.z;
        let rr = CAR_RADIUS + NPC_RADIUS;
        let d2 = dx * dx + dz * dz;
        if d2 < rr * rr {
            if d2 > 1.0e-4 {
                let dist = d2.sqrt();
                p.x = q.x + dx / dist * rr;
                p.z = q.z + dz / dist * rr;
            } else {
                p.x = old.x;
                p.z = old.z;
            }
            crashed = true;
        }
    }

    if crashed {
        car.speed *= 0.35;
    }
    car.bumped = crashed;

    tr.translation = p;
    tr.rotation = rot;
}

/// Визуал колёс: передние пивоты поворачиваются, все катятся.
pub fn wheel_visuals(
    car_q: Query<&Car, With<Car>>,
    mut pivots: Query<&mut Transform, With<FrontPivot>>,
    mut wheels: Query<&mut Transform, (With<Wheel>, Without<FrontPivot>)>,
) {
    let Ok(car) = car_q.single() else {
        return;
    };
    for mut t in &mut pivots {
        t.rotation = Quat::from_rotation_y(car.steer_vis);
    }
    let roll_rot = Quat::from_rotation_y(car.roll);
    for mut t in &mut wheels {
        t.rotation = Quat::from_rotation_x(FRAC_PI_2) * roll_rot;
    }
}

/// Пружинная chase-камера.
pub fn follow_camera(
    time: Res<Time>,
    mut cam_q: Query<&mut Transform, (With<FollowCamera>, Without<Car>)>,
    car_q: Query<(&Transform, &Car), With<Car>>,
) {
    let dt = time.delta_secs();
    let Ok((car_tr, _car)) = car_q.single() else {
        return;
    };
    let Ok(mut cam) = cam_q.single_mut() else {
        return;
    };
    let fwd = car_tr.rotation * Vec3::X;
    let desired = car_tr.translation - fwd * CAM_BACK + Vec3::Y * CAM_UP;
    let target = car_tr.translation + Vec3::Y * 1.4 + fwd * 3.0;
    let desired_rot = Transform::from_translation(desired).looking_at(target, Vec3::Y).rotation;

    let f = 1.0 - (-CAM_LERP * dt).exp();
    cam.translation = cam.translation.lerp(desired, f);
    cam.rotation = cam.rotation.lerp(desired_rot, f);
}
