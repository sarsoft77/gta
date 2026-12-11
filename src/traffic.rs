//! NPC-трафик: машинки ездят по дорогам города через перекрёстки.
//!
//! Маршрут — «ноги» между соседними перекрёстками: на подходе к перекрёстку
//! машина сходится с полосы к его центру, на выходе берёт новую полосу.
//! Правостороннее движение выходит само: полоса = перпендикулярное смещение
//! «вправо» от направления ноги, а встречная нога зеркалит её. Состояние
//! машинок живёт в ресурсе `Traffic` (не в компонентах) — так взаимная
//! проверка «кто впереди кого» обходится без B0001-конфликтов запросов.

use bevy::prelude::*;
use rand::prelude::*;
use rand::rngs::StdRng;

use crate::car::{Car, HeadLampMat, TailLampMat};
use crate::config::*;

/// Маркер корня NPC-машинки (по нему игрок ищет машины как «круги»).
#[derive(Component)]
pub struct Npc;

/// Одна нога маршрута + кинематика машинки.
struct NpcCar {
    ent: Entity,
    pos: Vec3,
    yaw: f32,
    speed: f32,
    /// крейсерская скорость, м/с (у каждой своя)
    cruise: f32,
    from: usize,
    to: usize,
    /// ещё не выбирал новую ногу на текущем перекрёстке
    can_turn: bool,
}

/// Весь трафик: граф перекрёстков + состояние машинок + генератор поворотов.
#[derive(Resource)]
pub struct Traffic {
    cars: Vec<NpcCar>,
    /// центры перекрёстков дорог
    its: Vec<Vec3>,
    /// индексы соседних перекрёстков (вдоль дорог)
    adj: Vec<Vec<usize>>,
    rng: StdRng,
    /// «стуки» NPC между собой, накопленные за кадр (0..∞, аудио забирает)
    pub bumps: f32,
}

impl Traffic {
    /// k ближайших NPC-машинок к точке `p` как (позиция, скорость) — чтобы
    /// звук мотора озвучивал только то, что рядом со слушателем.
    pub fn near(&self, p: Vec2, k: usize) -> Vec<(Vec3, f32)> {
        let mut scored: Vec<(f32, Vec3, f32)> = self
            .cars
            .iter()
            .map(|c| (p.distance_squared(Vec2::new(c.pos.x, c.pos.z)), c.pos, c.speed))
            .collect();
        scored.sort_by(|a, b| a.0.total_cmp(&b.0));
        scored
            .into_iter()
            .take(k)
            .map(|(_, pos, speed)| (pos, speed))
            .collect()
    }
}

/// Смещение полосы от центра дороги, м. Дорога шириной CELL — по полосе на направление.
const LANE_OFF: f32 = 5.0;
/// За сколько метров до перекрёстка машина сходится с полосы к его центру.
const LANE_FADE: f32 = 12.0;
/// За сколько метров до центра перекрёстка начинаем заходить на новую ногу:
/// на скорости 16 м/с радиус поворота ~6–8 м, у центра вписаться уже нельзя.
const TURN_R: f32 = 9.0;
/// Максимальная угловая скорость NPC, рад/с.
const TURN_RATE: f32 = 2.6;

/// Палитра корпусов NPC (sRGB).
const PAINT: [[f32; 3]; 8] = [
    [0.72, 0.10, 0.10], // красный
    [0.10, 0.25, 0.62], // синий
    [0.10, 0.42, 0.18], // зелёный
    [0.85, 0.45, 0.05], // оранжевый
    [0.85, 0.85, 0.88], // белый
    [0.10, 0.10, 0.12], // чёрный
    [0.30, 0.45, 0.50], // стальной
    [0.55, 0.25, 0.45], // фиолетовый
];

fn cell_center(i: i32, j: i32) -> Vec3 {
    let (x, z) = crate::city::cell_origin(i, j);
    Vec3::new(x + CELL / 2.0, ROAD_TOP, z + CELL / 2.0)
}

/// Полоса «справа от» направленной на `dir` ноги.
fn lane_of(dir: Vec3) -> Vec3 {
    dir.cross(Vec3::Y) * LANE_OFF
}

fn leg_dir(its: &[Vec3], from: usize, to: usize) -> Vec3 {
    let mut d = its[to] - its[from];
    d.y = 0.0;
    d.normalize_or(Vec3::X)
}

// ---------------------------------------------------------------------------
// Спавн и движение
// ---------------------------------------------------------------------------

/// Строит граф перекрёстков и сажает на него машинки. Вызывать ПОСЛЕ
/// `spawn_city` (нужна сетка дорог) и `car::spawn_car` (нужны общие
/// материалы фар/фонарей, чтобы ночью у NPC тоже горели огни).
pub fn spawn_traffic(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    tail_mat: Res<TailLampMat>,
    head_mat: Res<HeadLampMat>,
) {
    // узлы — все перекрёстки дорог: ячейки, у которых обе координаты кратны ROAD_EVERY
    let n = (GRID / ROAD_EVERY) as i32;
    let mut its = Vec::new();
    for jj in 0..n {
        for ii in 0..n {
            its.push(cell_center(ii * ROAD_EVERY as i32, jj * ROAD_EVERY as i32));
        }
    }
    let mut adj = vec![Vec::<usize>::new(); its.len()];
    for jj in 0..n {
        for ii in 0..n {
            let id = (jj * n + ii) as usize;
            if ii > 0 {
                adj[id].push(id - 1);
            }
            if ii + 1 < n {
                adj[id].push(id + 1);
            }
            if jj > 0 {
                adj[id].push(id - n as usize);
            }
            if jj + 1 < n {
                adj[id].push(id + n as usize);
            }
        }
    }

    let mut rng = StdRng::seed_from_u64(20261211);
    let wheel = crate::city::wheel_mesh(&mut meshes);
    let wheel_mat = materials.add(StandardMaterial {
        base_color: Color::WHITE,
        perceptual_roughness: 0.8,
        ..default()
    });
    let glass_mat = materials.add(StandardMaterial {
        base_color: Color::srgb(0.05, 0.08, 0.12),
        perceptual_roughness: 0.15,
        ..default()
    });
    let body = meshes.add(Cuboid::new(3.4, 0.55, 1.65));
    let cabin = meshes.add(Cuboid::new(1.5, 0.45, 1.3));
    let strip = meshes.add(Cuboid::new(0.08, 0.14, 1.1));
    let paints: Vec<Handle<StandardMaterial>> = PAINT
        .iter()
        .map(|c| {
            materials.add(StandardMaterial {
                base_color: Color::srgb(c[0], c[1], c[2]),
                perceptual_roughness: 0.35,
                ..default()
            })
        })
        .collect();

    let mut cars = Vec::new();
    for _ in 0..NPC_COUNT {
        let from = rng.random_range(0..its.len());
        let nb = &adj[from];
        let to = nb[rng.random_range(0..nb.len())];
        let dir = leg_dir(&its, from, to);
        let yaw = f32::atan2(-dir.z, dir.x);
        // стартуем вразнобой вдоль ноги, чтобы не стартовали колонной
        let t0 = rng.random_range(0.05..0.95);
        let lane = lane_of(dir);
        let pos = its[from].lerp(its[to], t0) + lane;
        let cruise = rng.random_range(NPC_SPEED.0..NPC_SPEED.1);
        let paint = paints[rng.random_range(0..paints.len())].clone();
        let ent = commands
            .spawn((
                Npc,
                Transform::from_translation(pos).with_rotation(Quat::from_rotation_y(yaw)),
            ))
            .with_children(|b| {
                b.spawn((
                    Mesh3d(body.clone()),
                    MeshMaterial3d::<StandardMaterial>(paint.clone()),
                    Transform::from_xyz(0.0, 0.55, 0.0),
                ));
                b.spawn((
                    Mesh3d(cabin.clone()),
                    MeshMaterial3d::<StandardMaterial>(glass_mat.clone()),
                    Transform::from_xyz(-0.15, 1.15, 0.0),
                ));
                // огни: хвост красный, нос белый — оба из общих с игроком
                // материалов, значит night-свечение daynight достаётся и им
                b.spawn((
                    Mesh3d(strip.clone()),
                    MeshMaterial3d::<StandardMaterial>(tail_mat.0.clone()),
                    Transform::from_xyz(-1.72, 0.62, 0.0),
                ));
                b.spawn((
                    Mesh3d(strip.clone()),
                    MeshMaterial3d::<StandardMaterial>(head_mat.0.clone()),
                    Transform::from_xyz(1.72, 0.62, 0.0),
                ));
                // колёса те же лего-что у игрока, но без вращения — с дистанции не видно
                for (x, z) in [(1.1, 1.05), (1.1, -1.05), (-1.1, 1.05), (-1.1, -1.05)] {
                    b.spawn((
                        Mesh3d(wheel.clone()),
                        MeshMaterial3d::<StandardMaterial>(wheel_mat.clone()),
                        Transform::from_xyz(x, WHEEL_R, z)
                            .with_rotation(Quat::from_rotation_x(std::f32::consts::FRAC_PI_2)),
                    ));
                }
            })
            .id();
        cars.push(NpcCar {
            ent,
            pos,
            yaw,
            speed: cruise,
            cruise,
            from,
            to,
            can_turn: true,
        });
    }
    commands.insert_resource(Traffic {
        cars,
        its,
        adj,
        rng,
        bumps: 0.0,
    });
}

/// Езда: полоса, торможение перед игроком и впереди идущими, выбор новой ноги
/// на перекрёстке. Потом — запись трансформов.
pub fn drive_traffic(
    time: Res<Time>,
    mut traffic: ResMut<Traffic>,
    player: Query<&GlobalTransform, With<Car>>,
    mut tr_q: Query<&mut Transform, With<Npc>>,
) {
    let dt = time.delta_secs().min(0.05);
    let ppos = player
        .single()
        .map(|g| {
            let p = g.translation();
            Vec2::new(p.x, p.z)
        })
        .unwrap_or(Vec2::ZERO);

    let n = traffic.cars.len();
    let snap: Vec<Vec3> = traffic.cars.iter().map(|c| c.pos).collect();
    // снимок скоростей до мутаций — по нему считаем встречность «стуков»
    let snap_v: Vec<Vec2> = traffic
        .cars
        .iter()
        .map(|c| Vec2::new(c.yaw.cos(), -c.yaw.sin()) * c.speed)
        .collect();
    // явный разбор по полям: ResMut дерафит весь ресурс целиком, а disjoint-заёмы
    // полей работают только через один &mut-посылок
    let t = &mut *traffic;
    let cars = &mut t.cars;
    let its = &t.its;
    let adj = &t.adj;
    let rng = &mut t.rng;
    let bumps = &mut t.bumps;

    for i in 0..n {
        let c = &mut cars[i];
        let fwd = Vec2::new(c.yaw.cos(), -c.yaw.sin());
        let pos2 = Vec2::new(c.pos.x, c.pos.z);

        // Перекрёсток: ногу выбираем, ещё не доехав до центра — на 16 м/с
        // радиус поворота ~6–8 м, с центра в поворот уже не вписаться
        if (its[c.to] - c.pos).length() < TURN_R && c.can_turn {
            let prev = c.from;
            c.from = c.to;
            let mut pool: Vec<usize> = adj[c.to].iter().copied().filter(|&x| x != prev).collect();
            if pool.is_empty() {
                pool.push(prev);
            }
            let in_dir = leg_dir(its, prev, c.to);
            let mut weighted = Vec::new();
            for &nb in &pool {
                // разворота нет, «прямо» вероятнее поворота
                let w = if leg_dir(its, c.to, nb).dot(in_dir) > 0.99 {
                    4
                } else {
                    1
                };
                for _ in 0..w {
                    weighted.push(nb);
                }
            }
            c.to = weighted[rng.random_range(0..weighted.len())];
            c.can_turn = false;
        } else if (its[c.to] - c.pos).length() >= TURN_R {
            // выехали из зоны поворота — на следующем перекрёстке можно снова
            c.can_turn = true;
        }

        // Цель — дальний перекрёсток + наша полоса (на подходе полоса гаснет)
        let dir = leg_dir(its, c.from, c.to);
        let b = its[c.to];
        let db = (b - c.pos).length();
        let lane = lane_of(dir) * ((db - 4.0) / LANE_FADE).clamp(0.0, 1.0);
        let mut to_t = b + lane - c.pos;
        to_t.y = 0.0;
        to_t = to_t.normalize_or(dir);

        // «впереди на дистанции» — тормозим до нуля
        let ahead = |q: Vec2, stop: f32| -> bool {
            let d = q - pos2;
            let along = d.dot(fwd);
            let lat = (d - along * fwd).length();
            along > 1.0 && along < stop && lat < 3.2
        };
        let mut want = c.cruise;
        if ahead(ppos, 9.0 + c.speed * 0.8) {
            want = 0.0;
        } else {
            for j in 0..n {
                // тормозной путь растёт со скоростью: иначе на скорости влетают в хвост
                if j != i && ahead(Vec2::new(snap[j].x, snap[j].z), 8.0 + c.speed) {
                    want = 0.0;
                    break;
                }
            }
        }
        // Дуга: цель сильно в стороне от курса — сбрасываем газ, иначе снос
        want *= 0.35 + 0.65 * Vec2::new(to_t.x, to_t.z).dot(fwd).clamp(0.0, 1.0);
        c.speed = if want > c.speed {
            want.min(c.speed + 5.0 * dt)
        } else {
            want.max(c.speed - 9.0 * dt)
        };

        // Рулим с ограниченным угловым темпом, а едем строго по курсу машины —
        // раньше позиция летела к цели и машины «поворачивали боком»
        let th = f32::atan2(-to_t.z, to_t.x);
        let mut dyaw = th - c.yaw;
        while dyaw > std::f32::consts::PI {
            dyaw -= std::f32::consts::TAU;
        }
        while dyaw < -std::f32::consts::PI {
            dyaw += std::f32::consts::TAU;
        }
        c.yaw += dyaw.clamp(-TURN_RATE * dt, TURN_RATE * dt);
        let fwd = Vec2::new(c.yaw.cos(), -c.yaw.sin());
        c.pos.x += fwd.x * c.speed * dt;
        c.pos.z += fwd.y * c.speed * dt;
        c.pos.y = ROAD_TOP;

        // расталкиваемся с соседями, если вписались (бывает при встрече на узком месте)
        let vi = fwd * c.speed;
        for j in 0..n {
            if j == i {
                continue;
            }
            let d = Vec2::new(c.pos.x - snap[j].x, c.pos.z - snap[j].z);
            let rr = NPC_RADIUS * 2.0;
            if d.length_squared() < rr * rr {
                let push = d.normalize_or(Vec2::Y);
                c.pos.x += push.x * 4.0 * dt;
                c.pos.z += push.y * 4.0 * dt;
                // сближались быстрее 1 м/с — это «стук», но слышен он только
                // вблизи игрока: чужие аварии в паре кварталов не должны долбить
                let rel = (vi - snap_v[j]).dot(push);
                if rel < -1.0 {
                    let dpl = Vec2::new(c.pos.x, c.pos.z).distance(ppos);
                    let near = (1.0 - dpl / 80.0).clamp(0.0, 1.0);
                    *bumps += (-rel / 10.0).min(1.0) * near;
                }
            }
        }
    }

    for c in traffic.cars.iter() {
        if let Ok(mut t) = tr_q.get_mut(c.ent) {
            t.translation = c.pos;
            t.rotation = Quat::from_rotation_y(c.yaw);
        }
    }
}

