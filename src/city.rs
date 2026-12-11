//! Процедурный лего-город: один большой меш с vertex colors (≈1 draw call),
//! сетка занятости для коллизий и точки респауна машинки.

use std::f32::consts::TAU;

use bevy::asset::RenderAssetUsages;
use bevy::light::NotShadowCaster;
use bevy::mesh::Indices;
use bevy::prelude::*;
use bevy::render::render_resource::PrimitiveTopology;
use rand::prelude::*;

use crate::config::*;

/// Палитра светлых «штукатурных» фасадов (sRGB 0..1)
const FACADES: [[f32; 3]; 6] = [
    [0.80, 0.78, 0.73], // тёплый серый
    [0.72, 0.78, 0.81], // голубоватый
    [0.84, 0.75, 0.62], // песочный
    [0.68, 0.73, 0.66], // шалфейный
    [0.81, 0.69, 0.63], // розовый
    [0.62, 0.65, 0.71], // сланцевый
];
const GLASS: [f32; 3] = [0.09, 0.13, 0.19]; // тёмное стекло окон
const DOOR: [f32; 3] = [0.06, 0.10, 0.16]; // дверь темнее окон

/// Осветнить/затемнить цвет на d (по всем каналам), с зажимом.
fn shade(c: [f32; 3], d: f32) -> [f32; 3] {
    [
        (c[0] + d).clamp(0.0, 1.0),
        (c[1] + d).clamp(0.0, 1.0),
        (c[2] + d).clamp(0.0, 1.0),
    ]
}

const GRASS: [f32; 3] = [0.41, 0.65, 0.36];
const PARK: [f32; 3] = [0.28, 0.62, 0.30];
const ROAD: [f32; 3] = [0.055, 0.055, 0.065]; // тёмный асфальт (тонмаппинг сильно светлит)
const WALK: [f32; 3] = [0.60, 0.60, 0.63]; // светло-серый тротуар под кварталами
const POLE: [f32; 3] = [0.22, 0.22, 0.24]; // тёмный металл фонарных столбов
const MARK: [f32; 3] = [0.98, 0.98, 0.87];
const WALL: [f32; 3] = [0.45, 0.47, 0.50];
const TRUNK: [f32; 3] = [0.36, 0.20, 0.10];
const LEAF: [f32; 3] = [0.13, 0.55, 0.16];

/// Направление «на солнце» при angle=0: восток (+X), высота ~12°.
/// Риг солнца из daynight.rs крутит это направление вокруг оси Z — так
/// солнце ходит по дуге восток→зенит→запад. Свет синхронизирован там же.
pub const SUN_DIR: [f32; 3] = [0.978, 0.208, 0.0];

/// Радиус небесного купола.
pub const SKY_R: f32 = 3200.0;

/// Цвета полос неба (zenit → горизонт) в HDR: тонмаппинг приглушает, поэтому
/// значения выше 1. daynight множит их на «дневной» коэффициент.
pub const SKY_COLS: [[f32; 3]; 4] = [
    [0.80, 2.10, 4.30], // зенит — сочно-синий
    [1.10, 2.60, 4.35], // верхний пояс
    [1.55, 2.85, 4.35], // нижний пояс
    [2.10, 3.00, 4.20], // дымка у горизонта
];

/// Материалы, чьё свечение daynight регулирует по времени суток.
/// SkyBands — 4 emissive-материала полос неба (zenit → горизонт).
#[derive(Resource)]
pub struct SkyBands(pub Vec<Handle<StandardMaterial>>);
#[derive(Resource)]
pub struct WindowGlow(pub Handle<StandardMaterial>);
#[derive(Resource)]
pub struct LampGlow(pub Handle<StandardMaterial>);
#[derive(Resource)]
#[allow(dead_code)] // ресурс готов под будущие настройки самого диска (цвет/вспышка)
pub struct SunMat(pub Handle<StandardMaterial>);
/// Меш солнечного диска — рига из daynight.rs вращает его вместе со светом.
#[derive(Resource)]
pub struct SunMesh(pub Handle<Mesh>);
/// Позиции фонарных головок — по ним daynight расставляет точечные света.
#[derive(Resource)]
pub struct LampSpots(pub Vec<Vec3>);

/// Маркер-компонент всего города.
#[derive(Component)]
pub struct City;

/// Сетка занятости ячеек (по ней же — коллизии со зданиями/парками/стенами).
#[derive(Resource)]
pub struct CityGrid {
    pub blocked: Vec<bool>,
}

impl CityGrid {
    #[inline]
    pub fn is_blocked(&self, i: i32, j: i32) -> bool {
        if i < 0 || j < 0 || i >= GRID as i32 || j >= GRID as i32 {
            return true;
        }
        self.blocked[j as usize * GRID + i as usize]
    }

    /// Индекс ячейки по мировой позиции.
    #[inline]
    pub fn cell_of(pos: Vec2) -> (i32, i32) {
        (
            ((pos.x + OFFSET) / CELL).floor() as i32,
            ((pos.y + OFFSET) / CELL).floor() as i32,
        )
    }

    /// Близкая к центру свободная клетка, дорога вдоль оси X (для респауна).
    pub fn spawn_spot(&self) -> (Vec3, f32) {
        let c = GRID as i32 / 2;
        let mut best: Option<(f32, i32, i32)> = None;
        for i in 0..GRID as i32 {
            for j in 0..GRID as i32 {
                let along_x = j % ROAD_EVERY as i32 == 0 && i % ROAD_EVERY as i32 != 0;
                if along_x && !self.is_blocked(i, j) {
                    let d = ((i - c) as f32).powi(2) + ((j - c) as f32).powi(2);
                    if best.is_none_or(|(bd, _, _)| d < bd) {
                        best = Some((d, i, j));
                    }
                }
            }
        }
        let (_, i, j) = best.unwrap_or((c as f32 * 2., c, c));
        (cell_center(i, j), 0.0)
    }
}

pub(crate) fn cell_origin(i: i32, j: i32) -> (f32, f32) {
    (i as f32 * CELL - OFFSET, j as f32 * CELL - OFFSET)
}

fn cell_center(i: i32, j: i32) -> Vec3 {
    let (x, z) = cell_origin(i, j);
    Vec3::new(x + CELL / 2.0, 0.0, z + CELL / 2.0)
}

// ---------------------------------------------------------------------------
// Простейший билдер меша: кубы/пластины/цилиндры с flat-нормалями и vertex color.
// ---------------------------------------------------------------------------

pub struct MeshBuilder {
    pos: Vec<[f32; 3]>,
    normal: Vec<[f32; 3]>,
    color: Vec<[f32; 4]>,
    idx: Vec<u32>,
}

impl MeshBuilder {
    fn new() -> Self {
        Self {
            pos: Vec::new(),
            normal: Vec::new(),
            color: Vec::new(),
            idx: Vec::new(),
        }
    }

    /// Quad из 4 вершин, обход CCW снаружи; треугольники (a,b,c),(a,c,d).
    fn quad(&mut self, p: [[f32; 3]; 4], n: [f32; 3], c: [f32; 3]) {
        let base = self.pos.len() as u32;
        for v in p {
            self.pos.push(v);
            self.normal.push(n);
            self.color.push([c[0], c[1], c[2], 1.0]);
        }
        self.idx
            .extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }

    /// Quad, повёрнутый лицом ВНУТРЬ (купол неба): tris (a,c,b),(a,d,c).
    /// p — вершины в «внешней» конвенции CCW, n — внешняя нормаль (разворачиваем сами).
    fn quad_back2(&mut self, p: [[f32; 3]; 4], n: [f32; 3], c: [[f32; 3]; 4]) {
        let base = self.pos.len() as u32;
        for (v, col) in p.iter().zip(c.iter()) {
            self.pos.push(*v);
            self.normal.push([-n[0], -n[1], -n[2]]);
            self.color.push([col[0], col[1], col[2], 1.0]);
        }
        self.idx
            .extend_from_slice(&[base, base + 2, base + 1, base, base + 3, base + 2]);
    }

    fn tri_back(&mut self, p: [[f32; 3]; 3], n: [f32; 3], c: [f32; 3]) {
        let base = self.pos.len() as u32;
        for v in p {
            self.pos.push(v);
            self.normal.push([-n[0], -n[1], -n[2]]);
            self.color.push([c[0], c[1], c[2], 1.0]);
        }
        self.idx.extend_from_slice(&[base, base + 2, base + 1]);
    }

    /// Одна полоса небесного купола (0 — шапка-зенит, 1..3 — пояса к
    /// горизонту). Смотрит внутрь. В 0.20 нет unlit-материала, поэтому каждая
    /// полоса получает СВОЙ emissive-материал (см. SkyBands в spawn_city):
    /// свет солнца к куполу не прилагается, цвет не зависит от времени суток
    /// и не темнеет, когда солнце уходит за горизонт.
    pub fn sky(&mut self, band: usize) {
        const R: f32 = 3200.0;
        const SEG: usize = 40;
        let el = [75.0f32, 45.0, 20.0, 0.0];
        let ring = |elev_deg: f32| -> (f32, f32) {
            let e = elev_deg.to_radians();
            (e.sin() * R, e.cos() * R)
        };
        if band == 0 {
            // шапка: веер от полюса к первому кольцу
            let (y0, r0) = ring(el[0]);
            let top = [0.0f32, R, 0.0];
            for i in 0..SEG {
                let a = i as f32 / SEG as f32 * TAU;
                let b = (i + 1) as f32 / SEG as f32 * TAU;
                let pa = [a.cos() * r0, y0, a.sin() * r0];
                let pb = [b.cos() * r0, y0, b.sin() * r0];
                self.tri_back([top, pa, pb], SUN_DIR, SKY_COLS[0]);
            }
        } else {
            let lvl = band - 1;
            let (ya, ra) = ring(el[lvl]);
            let (yb, rb) = ring(el[lvl + 1]);
            let (cta, ctb) = (SKY_COLS[lvl], SKY_COLS[lvl + 1]);
            for i in 0..SEG {
                let a = i as f32 / SEG as f32 * TAU;
                let b = (i + 1) as f32 / SEG as f32 * TAU;
                let ta = [a.cos() * ra, ya, a.sin() * ra];
                let tb = [b.cos() * ra, ya, b.sin() * ra];
                let ba = [a.cos() * rb, yb, a.sin() * rb];
                let bb = [b.cos() * rb, yb, b.sin() * rb];
                // внешний CCW: tb -> bb -> ba -> ta
                self.quad_back2([tb, bb, ba, ta], SUN_DIR, [cta, ctb, ctb, cta]);
            }
        }
    }

    /// «Солнечный диск»: квадратной формы пластинка-солнце как на детских
    /// рисунках и в LEGO-сценах. С intentionally pulled inward (0.93 R), так
    /// чтобы он не пересекался с полосами купола по глубине (Z-fighting),
    /// а нормали направлены в сторону света, чтобы диск светился полностью.
    pub fn sun(&mut self) {
        const R: f32 = 3200.0;
        let dir = Vec3::from_array(SUN_DIR);
        let c = dir * (R * 0.93);
        let u = dir.cross(Vec3::Y).normalize();
        let v = dir.cross(u).normalize();
        let s = 235.0;
        let col = [6.0f32, 5.2, 3.2];
        // quad_back2 инвертирует переданную нормаль, поэтому сюда подаём
        // -SUN_DIR: на выходе нормаль будет смотреть на солнце
        let nrm = [-SUN_DIR[0], -SUN_DIR[1], -SUN_DIR[2]];
        let q = |su: f32, sv: f32| -> [f32; 3] { (c + u * su + v * sv).to_array() };
        self.quad_back2(
            [q(-s, -s), q(-s, s), q(s, s), q(s, -s)],
            nrm,
            [col, col, col, col],
        );
        // «лучи» — две перпендикулярные перекладины того же цвета
        let t = s * 0.28;
        let l = s * 1.45;
        self.quad_back2([q(-l, -t), q(-l, t), q(l, t), q(l, -t)], nrm, [col; 4]);
        self.quad_back2([q(-t, -l), q(-t, l), q(t, l), q(t, -l)], nrm, [col; 4]);
    }

    pub fn box_(&mut self, center: [f32; 3], size: [f32; 3], c: [f32; 3]) {
        let [cx, cy, cz] = center;
        let (hx, hy, hz) = (size[0] * 0.5, size[1] * 0.5, size[2] * 0.5);
        // Грани перечислены CCW с внешней стороны (нормаль = (b-a)x(c-a)).
        // верх (+y)
        self.quad(
            [[cx - hx, cy + hy, cz - hz], [cx - hx, cy + hy, cz + hz], [cx + hx, cy + hy, cz + hz], [cx + hx, cy + hy, cz - hz]],
            [0.0, 1.0, 0.0], c,
        );
        // низ (-y)
        self.quad(
            [[cx - hx, cy - hy, cz - hz], [cx + hx, cy - hy, cz - hz], [cx + hx, cy - hy, cz + hz], [cx - hx, cy - hy, cz + hz]],
            [0.0, -1.0, 0.0], c,
        );
        // право (+x)
        self.quad(
            [[cx + hx, cy - hy, cz - hz], [cx + hx, cy + hy, cz - hz], [cx + hx, cy + hy, cz + hz], [cx + hx, cy - hy, cz + hz]],
            [1.0, 0.0, 0.0], c,
        );
        // лево (-x)
        self.quad(
            [[cx - hx, cy - hy, cz + hz], [cx - hx, cy + hy, cz + hz], [cx - hx, cy + hy, cz - hz], [cx - hx, cy - hy, cz - hz]],
            [-1.0, 0.0, 0.0], c,
        );
        // зад (+z)
        self.quad(
            [[cx - hx, cy - hy, cz + hz], [cx + hx, cy - hy, cz + hz], [cx + hx, cy + hy, cz + hz], [cx - hx, cy + hy, cz + hz]],
            [0.0, 0.0, 1.0], c,
        );
        // перед (-z)
        self.quad(
            [[cx - hx, cy - hy, cz - hz], [cx - hx, cy + hy, cz - hz], [cx + hx, cy + hy, cz - hz], [cx + hx, cy - hy, cz - hz]],
            [0.0, 0.0, -1.0], c,
        );
    }

    /// Лего-штырёк: нижнее основание на `y0`, без нижнего торца.
    pub fn stud(&mut self, cx: f32, y0: f32, cz: f32, h: f32, seg: usize, c: [f32; 3]) {
        let r = STUD_R;
        let y1 = y0 + h;
        for i in 0..seg {
            let a = i as f32 / seg as f32 * TAU;
            let b = (i + 1) as f32 / seg as f32 * TAU;
            let (ax, az) = (a.cos(), a.sin());
            let (bx, bz) = (b.cos(), b.sin());
            let m = (a + b) * 0.5;
            self.quad(
                [
                    [cx + r * ax, y0, cz + r * az],
                    [cx + r * ax, y1, cz + r * az],
                    [cx + r * bx, y1, cz + r * bz],
                    [cx + r * bx, y0, cz + r * bz],
                ],
                [m.cos(), 0.0, m.sin()],
                c,
            );
            // сегмент верхней крышки — обмотка против часовой сверху: (center, b, a)
            let base = self.pos.len() as u32;
            for v in [
                [cx, y1, cz],
                [cx + r * bx, y1, cz + r * bz],
                [cx + r * ax, y1, cz + r * az],
            ] {
                self.pos.push(v);
                self.normal.push([0.0, 1.0, 0.0]);
                self.color.push([c[0], c[1], c[2], 1.0]);
            }
            self.idx.extend_from_slice(&[base, base + 1, base + 2]);
        }
    }

    /// Цилиндр с осью Y (оба торца); торцы можно красить другим цветом.
    pub fn cyl(&mut self, center: [f32; 3], r: f32, h: f32, seg: usize, c: [f32; 3], cap: [f32; 3]) {
        let [cx, cy, cz] = center;
        let (y0, y1) = (cy - h * 0.5, cy + h * 0.5);
        for i in 0..seg {
            let a = i as f32 / seg as f32 * TAU;
            let b = (i + 1) as f32 / seg as f32 * TAU;
            let (ax, az) = (a.cos(), a.sin());
            let (bx, bz) = (b.cos(), b.sin());
            let m = (a + b) * 0.5;
            self.quad(
                [
                    [cx + r * ax, y0, cz + r * az],
                    [cx + r * ax, y1, cz + r * az],
                    [cx + r * bx, y1, cz + r * bz],
                    [cx + r * bx, y0, cz + r * bz],
                ],
                [m.cos(), 0.0, m.sin()],
                c,
            );
            // верхняя и нижняя крышки — «ступичное» светло-серое дно, как у LEGO-колес.
            // Обмотка против часовой СВИДЕТЕЛИ НОРМАЛИ: сверху (center, b, a),
            // снизу (center, a, b) — иначе треугольники режутся back-face culling'ом.
            let base = self.pos.len() as u32;
            for v in [
                [cx, y1, cz],
                [cx + r * bx, y1, cz + r * bz],
                [cx + r * ax, y1, cz + r * az],
            ] {
                self.pos.push(v);
                self.normal.push([0.0, 1.0, 0.0]);
                self.color.push([cap[0], cap[1], cap[2], 1.0]);
            }
            self.idx.extend_from_slice(&[base, base + 1, base + 2]);
            let base = self.pos.len() as u32;
            for v in [
                [cx, y0, cz],
                [cx + r * ax, y0, cz + r * az],
                [cx + r * bx, y0, cz + r * bz],
            ] {
                self.pos.push(v);
                self.normal.push([0.0, -1.0, 0.0]);
                self.color.push([cap[0], cap[1], cap[2], 1.0]);
            }
            self.idx.extend_from_slice(&[base, base + 1, base + 2]);
        }
    }

    fn finish(self) -> Mesh {
        Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, self.pos)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, self.normal)
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, self.color)
        .with_inserted_indices(Indices::U32(self.idx))
    }
}

/// Раскладывает штырьки сеткой `count x count` по верхней грани размером `side`.
fn studs_square(b: &mut MeshBuilder, cx: f32, y0: f32, cz: f32, side: f32, c: [f32; 3]) {
    let count = (side / STUD_PITCH).floor().max(1.0) as i32;
    let pitch = side / count as f32;
    for kx in 0..count {
        for kz in 0..count {
            let x = cx - side / 2.0 + pitch * (kx as f32 + 0.5);
            let z = cz - side / 2.0 + pitch * (kz as f32 + 0.5);
            b.stud(x, y0, z, STUD_H, 8, c);
        }
    }
}

// ---------------------------------------------------------------------------
// Генерация
// ---------------------------------------------------------------------------

pub fn spawn_city(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let mut rng = StdRng::seed_from_u64(20261210);
    let mut city_b = MeshBuilder::new(); // дороги, дома, столбы
    let mut win_b = MeshBuilder::new(); // стёкла — отдельный материал со свечением
    let mut lamp_b = MeshBuilder::new(); // фонарные головки — светятся ночью
    let mut blocked = vec![false; GRID * GRID];
    let mut lamp_spots: Vec<Vec3> = Vec::new();

    // земля-«пластина» под всем городом: достаточно широкая, чтобы скрывать
    // ушедшее за горизонт солнце (купол имеет радиус SKY_R)
    city_b.box_(
        [0.0, -0.15, 0.0],
        [SKY_R * 2.3, 0.2, SKY_R * 2.3],
        GRASS,
    );

    let last = GRID as i32 - 1;
    for i in 0..GRID as i32 {
        for j in 0..GRID as i32 {
            let edge = i == 0 || j == 0 || i == last || j == last;
            let road = i % ROAD_EVERY as i32 == 0 || j % ROAD_EVERY as i32 == 0 || edge;
            let (x0, z0) = cell_origin(i, j);
            let (cx, cz) = (x0 + CELL / 2.0, z0 + CELL / 2.0);
            let cell_idx = j as usize * GRID + i as usize;

            if road {
                // соседние плиты перекрываются на 0.5 м: на одной высоте их верх
                // дрался за пиксели (z-fighting), разводим по чётности на 4 мм
                let dip = if (i + j) % 2 == 0 { 0.0 } else { -0.004 };
                let th = ROAD_TOP + dip;
                city_b.box_([cx, th * 0.5, cz], [CELL + 0.5, th, CELL + 0.5], ROAD);
                if edge {
                    // внешняя граница: стена, на неё не заехать
                    blocked[cell_idx] = true;
                    let wh = 6.0;
                    if i == 0 {
                        city_b.box_([x0 + 0.7, wh / 2.0, cz], [1.4, wh, CELL + 0.5], WALL);
                    }
                    if i == last {
                        city_b.box_([x0 + CELL - 0.7, wh / 2.0, cz], [1.4, wh, CELL + 0.5], WALL);
                    }
                    if j == 0 {
                        city_b.box_([cx, wh / 2.0, z0 + 0.7], [CELL + 0.5, wh, 1.4], WALL);
                    }
                    if j == last {
                        city_b.box_([cx, wh / 2.0, z0 + CELL - 0.7], [CELL + 0.5, wh, 1.4], WALL);
                    }
                } else {
                    // прерывистая разметка посередине полос
                    let i_road = i % ROAD_EVERY as i32 == 0;
                    let j_road = j % ROAD_EVERY as i32 == 0;
                    if i_road && !j_road {
                        city_b.box_([cx, 0.17, cz], [0.5, 0.06, CELL * 0.3], MARK);
                    } else if j_road && !i_road {
                        city_b.box_([cx, 0.17, cz], [CELL * 0.3, 0.06, 0.5], MARK);
                    }
                }
                continue;
            }

            blocked[cell_idx] = true;

            // плита квартала-тротуара: дома и парки встают на неё, а не висят
            // над газоном; верх чуть выше дороги — стык не дерётся по z
            // тротуар шире (посадочная CELL - 8): по периметру квартала есть
            // место и для дома, и для фонарных столбов у края дороги
            let walk = ROAD_TOP + 0.015;
            city_b.box_(
                [cx, (walk - 0.16) / 2.0, cz],
                [CELL + 0.5, walk + 0.16, CELL + 0.5],
                WALK,
            );

            // фонарные столбы: северо-западный и юго-восточный углы квартала —
            // так пересечения улиц освещены, но не превращаются в чащежку столбов;
            // у каждого углового столба рукав с лампой смотрит на проезжую часть
            if i % ROAD_EVERY as i32 == 1 && j % ROAD_EVERY as i32 == 1 {
                let (bx, bz) = (x0 + 0.9, z0 + 0.9);
                let (ex, ez) = (x0 + 3.0 * CELL - 0.9, z0 + 3.0 * CELL - 0.9);
                for (px, pz, sx, sz) in [(bx, bz, -1.0f32, -1.0f32), (ex, ez, 1.0, 1.0)] {
                    city_b.box_([px, (walk + 5.4) / 2.0, pz], [0.22, 5.4 - walk, 0.22], POLE);
                    city_b.box_([px, 5.5, pz + sz * 0.55], [0.16, 0.16, 1.1], POLE);
                    let ly = 5.3;
                    lamp_b.box_([px, ly, pz + sz * 1.05], [0.35, 0.28, 0.5], [1.0, 0.9, 0.7]);
                    lamp_spots.push(Vec3::new(px, ly, pz + sz * 1.05));
                    // рукав смотрит вдоль Z; для парности поставим и вдоль X
                    city_b.box_([px + sx * 0.55, 5.5, pz], [1.1, 0.16, 0.16], POLE);
                    lamp_b.box_([px + sx * 1.05, ly, pz], [0.5, 0.28, 0.35], [1.0, 0.9, 0.7]);
                    lamp_spots.push(Vec3::new(px + sx * 1.05, ly, pz));
                }
            }

            // удалённость от центра города: 0 — ядро, 1 — окраина; ядро застраиваем выше
            let dist = (((i - last / 2).abs().max((j - last / 2).abs())) as f32
                / (last / 2).max(1) as f32)
                .min(1.0);
            let roll = rng.random_range(0..23);

            if roll == 0 {
                // парк
                city_b.box_([cx, walk + 0.2, cz], [CELL - 3.0, 0.4, CELL - 3.0], PARK);
                let n = rng.random_range(1..=3);
                for _ in 0..n {
                    let tx = cx + rng.random_range(-7.0..7.0);
                    let tz = cz + rng.random_range(-7.0..7.0);
                    city_b.box_([tx, walk + 1.6, tz], [1.0, 2.4, 1.0], TRUNK);
                    city_b.box_([tx, walk + 3.8, tz], [2.6, 2.2, 2.6], LEAF);
                    studs_square(&mut city_b, tx, walk + 4.9, tz, 2.6, LEAF);
                }
            } else if roll == 1 {
                // пустырь: просто газон внутри квартала
                city_b.box_([cx, walk + 0.02, cz], [CELL - 1.5, 0.04, CELL - 1.5], PARK);
            } else {
                // Здание: простой параллелепипед с карнизами по этажам,
                // сеткой окон на всех фасадах и дверью на южном (-Z);
                // чем ближе к ядру, тем выше максимум этажей
                let col = FACADES[rng.random_range(0..FACADES.len())];
                let floors_max = ((1.0 - dist) * MAX_FLOORS as f32 + 1.0).round() as usize;
                let floors = rng.random_range(1..=floors_max.clamp(1, MAX_FLOORS));
                let side = CELL - 8.0;
                let h = floors as f32 * FLOOR_H;
                city_b.box_([cx, walk + h * 0.5, cz], [side, h, side], col);
                // карнизы по уровням межэтажных перекрытий
                let mut fy = walk + FLOOR_H;
                for _ in 1..floors {
                    city_b.box_([cx, fy, cz], [side + 0.3, 0.4, side + 0.3], shade(col, -0.08));
                    fy += FLOOR_H;
                }
                // парапет по краю плоской крыши
                let py = walk + h + 0.3;
                let par = shade(col, -0.12);
                city_b.box_([cx, py, cz + side * 0.5], [side + 0.4, 0.6, 0.4], par);
                city_b.box_([cx, py, cz - side * 0.5], [side + 0.4, 0.6, 0.4], par);
                city_b.box_([cx + side * 0.5, py, cz], [0.4, 0.6, side + 0.4], par);
                city_b.box_([cx - side * 0.5, py, cz], [0.4, 0.6, side + 0.4], par);
                // вентблок на крыше
                let ax = cx + rng.random_range(-4.0..4.0);
                let az = cz + rng.random_range(-4.0..4.0);
                city_b.box_([ax, walk + h + 0.3, az], [1.8, 0.6, 1.2], shade(col, -0.18));
                // окна: колонны на каждом фасаде, на каждом этаже; стёкла —
                // отдельным мешом, чтобы ночью зажигаться тёплым светом
                let wcols = (side / 6.0) as i32;
                for f in 0..floors {
                    let wy = walk + f as f32 * FLOOR_H + FLOOR_H * 0.58;
                    for k in 0..wcols {
                        let off = (k as f32 - (wcols - 1) as f32 * 0.5) * 6.0;
                        win_b.box_([cx + side * 0.5, wy, cz + off], [0.3, 2.6, 2.4], GLASS);
                        win_b.box_([cx - side * 0.5, wy, cz + off], [0.3, 2.6, 2.4], GLASS);
                        win_b.box_([cx + off, wy, cz + side * 0.5], [2.4, 2.6, 0.3], GLASS);
                        if f != 0 {
                            // первый этаж -Z фасада занят входной группой
                            win_b.box_([cx + off, wy, cz - side * 0.5], [2.4, 2.6, 0.3], GLASS);
                        }
                    }
                }
                // входная группа: двойная дверь и козырёк над ней
                let dy = walk + 1.8;
                city_b.box_([cx, dy, cz - side * 0.5], [3.2, 3.6, 0.4], DOOR);
                city_b.box_([cx, walk + 4.7, cz - side * 0.5 - 0.6], [4.2, 0.3, 1.6], par);
            }
        }
    }

    commands.insert_resource(CityGrid { blocked });
    commands.insert_resource(LampSpots(lamp_spots));

    // основной меш города
    commands.spawn((
        City,
        Mesh3d(meshes.add(city_b.finish())),
        MeshMaterial3d::<StandardMaterial>(materials.add(StandardMaterial {
            base_color: Color::WHITE,
            perceptual_roughness: 0.85,
            ..default()
        })),
    ));

    // стёкла окон — свой материал: ночью daynight даст ему тёплый emissive
    let win_mat = materials.add(StandardMaterial {
        base_color: Color::srgb(0.05, 0.08, 0.12),
        perceptual_roughness: 0.12,
        ..default()
    });
    commands.insert_resource(WindowGlow(win_mat.clone()));
    commands.spawn((
        Mesh3d(meshes.add(win_b.finish())),
        MeshMaterial3d::<StandardMaterial>(win_mat),
        NotShadowCaster,
    ));

    // фонарные головки — вечером загораются, светят pooled точечными светами
    let lamp_mat = materials.add(StandardMaterial {
        base_color: Color::linear_rgb(0.7, 0.62, 0.45),
        perceptual_roughness: 0.4,
        ..default()
    });
    commands.insert_resource(LampGlow(lamp_mat.clone()));
    commands.spawn((
        Mesh3d(meshes.add(lamp_b.finish())),
        MeshMaterial3d::<StandardMaterial>(lamp_mat),
        NotShadowCaster,
    ));

    // солнце — отдельный меш, его вращает рига из daynight.rs
    let mut sunb = MeshBuilder::new();
    sunb.sun();
    commands.insert_resource(SunMesh(meshes.add(sunb.finish())));

    // небо: 4 светящиеся полосы (солнце — отдельный меш). base_color чёрный,
    // чтобы направленный свет не «красил» купол; яркость полос правит daynight.
    // cull_mode None + fog_enabled false: купол видим изнутри и не тонет в тумане
    let mut band_mats = Vec::with_capacity(4);
    for b in 0..4 {
        let mat = materials.add(StandardMaterial {
            base_color: Color::BLACK,
            perceptual_roughness: 1.0,
            emissive: LinearRgba::new(SKY_COLS[b][0], SKY_COLS[b][1], SKY_COLS[b][2], 1.0),
            cull_mode: None,
            fog_enabled: false,
            ..default()
        });
        band_mats.push(mat.clone());
        let mut skyb = MeshBuilder::new();
        skyb.sky(b);
        commands.spawn((
            Mesh3d(meshes.add(skyb.finish())),
            MeshMaterial3d::<StandardMaterial>(mat),
            NotShadowCaster,
        ));
    }
    commands.insert_resource(SkyBands(band_mats));
}

/// Форма колеса LEGO: ось вдоль Y до поворота трансформом.
/// Широкая резина, большой серебристый хаб — как у «легаспи»-моделей.
pub fn wheel_mesh(meshes: &mut ResMut<Assets<Mesh>>) -> Handle<Mesh> {
    let mut b = MeshBuilder::new();
    // покрышка
    b.cyl(
        [0.0, 0.0, 0.0],
        0.58,
        0.4,
        24,
        [0.12, 0.12, 0.13],
        [0.18, 0.18, 0.19],
    );
    // светлый хаб чуть выступает с обеих сторон
    for y in [-0.2, 0.2] {
        b.cyl([0.0, y, 0.0], 0.4, 0.04, 18, [0.82, 0.82, 0.85], [0.9, 0.9, 0.92]);
    }
    meshes.add(b.finish())
}
