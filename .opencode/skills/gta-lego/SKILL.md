---
name: GTA Lego
description: Build, run, and debug the LEGO-GTA toy-car game (Rust + Bevy 0.20, windows-gnu via scoop). Use for any cargo/build/run work, Bevy 0.20 API pitfalls, or toolchain/PATH issues in this project.
---

# LEGO-GTA (Rust + Bevy 0.20)

Игрушечная машинка ездит по городу из лего-кирпичей. Bevy ECS, всё генерится
процедурно в одном меше с vertex colors (один draw call). Без ассетов.

## Toolchain (важно: rust не в PATH по умолчанию!)

Rust ставится через **scoop rustup-gnu** (GNU toolchain), линковка — **scoop mingw**.
В каждый новый shell-вызов нужно добавлять PATH:

```powershell
$env:PATH = 'C:\Users\User\scoop\apps\rustup-gnu\current\.cargo\bin;C:\Users\User\scoop\apps\mingw\current\bin;' + $env:PATH
```

Проверка: `rustc -vV` → host `x86_64-pc-windows-gnu`, rustup 1.29.3.
Если toolchain не выбран: `rustup default stable-x86_64-pc-windows-gnu`.
MSVC Build Tools НЕ нужны (windows-gnu + Vulkan-бэкенд wgpu).

## Команды

Быстрее всего через `make` (GNU make из scoop mingw; PATH toolchain там уже прописан):

```powershell
make check    # cargo check
make build    # cargo build --release
make run      # убить старую игру, собрать, запустить окно (не ждёт выхода!)
make kill     # taskkill gta-lego.exe
```

Ручные команды (если make недоступен, PATH из блока выше обязателен):

```powershell
cargo check            # быстрая проверка (после первой сборки ~минута)
cargo build --release  # первая сборка 5–15 минут!
cargo run --release    # запуск игры (в фоне, не ждать окончания!)
cargo clippy
```

- Первую полную сборку Bevy запускать **в фоне** (флаг background) — она долгая.
- Игру запускать только в фоне; завершать `taskkill /F /IM gta-lego.exe`.
- Если exe запускается и сразу падает без окна — скорее всего DLL от mingw:
  скопировать `*.dll` из `C:\Users\User\scoop\apps\mingw\current\bin` в `target\release\`
  или запускать с PATH из блока выше.

## Структура src

```
src/main.rs          — App, окно, порядок систем (день/ночь раньше физики/камеры)
src/config.rs        — размеры мира/сетки/физики + DAY_LENGTH (единственный источник констант)
src/city.rs          — MeshBuilder + генератор города + CityGrid + купол неба/фонари
src/daynight.rs      — цикл суток: рига солнца, небо/emissive, пул точечных фонарей
src/car.rs           — спавн машины, фары-прожекторы, аркадная физика, коллизии, chase-камера
src/traffic.rs       — NPC-трафик (граф перекрёстков, полосы, торможение; состояние в ресурсе Traffic)
src/audio.rs         — звук: мотор-луп громкостью/питчем от скорости + гудок на H
src/ui.rs            — HUD (спидометр + часы HH:MM, латиница/цифры)
```

Город = одна сетка GRID×GRID ячеек CELL метров; дороги там, где `i % 4 == 0`
или `j % 4 == 0`; здания/парки — остальные. Коллизии: `CityGrid::is_blocked`
по координатам ячейки, машина — круг CAR_RADIUS, скольжение вдоль стен.

## Bevy 0.20 API — грабли (в 0.20 ломается код от 0.13–0.16)

- **Нет** `*Bundle`: вместо `Camera3dBundle` → компонент `Camera3d`;
  вместо `PbrBundle` → `Mesh3d(handle)` + `MeshMaterial3d::<StandardMaterial>(handle)`
  (или `MeshMaterial3d(materials.add(...))` — выведется само).
- `Box` переименован в `Cuboid::new(x, y, z)`; есть `Cylinder::new(r, h)`.
- Тексты: `Text::new("...")` + `Node { position_type: PositionType::Absolute,
  top: px(12), left: px(12), ..default() }`; цвет — компонент `TextColor`,
  размер — `TextFont::from_font_size(24.)`.
- Ввод: `Res<ButtonInput<KeyCode>>`, клавиши `KeyCode::KeyW`, `KeyCode::Space`...
- Свет: `DirectionalLight { shadow_maps_enabled: true, ... }`
  (не `shadows_enabled`), `illuminance` в люксах (~100_000 = солнце).
- Кастомные меш-примитивы: `Mesh::new(PrimitiveTopology::TriangleList,
  RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD)` +
  `with_inserted_attribute(Mesh::ATTRIBUTE_POSITION/NORMAL/COLOR_0/UV_0, ...)` +
  `with_inserted_indices(Indices::U32(...))`. Импорт:
  `bevy::asset::RenderAssetUsages`, `bevy::render::render_resource::PrimitiveTopology`,
  `bevy::mesh::Indices`.
- Фон неба по умолчанию рисуется default-окружением DefaultPlugins —
  не добавлять ClearColor (удалён из привычного места).
- Material с vertex colors: `StandardMaterial { base_color: Color::WHITE,
  ..default() }` + атрибут `Mesh::ATTRIBUTE_COLOR` (RGBA f32). В 0.20 у
  StandardMaterial НЕТ полей `roughness`/`metallic` (рефренность разъехала по
  `*_channel`-структурах) — не добавляй их.
- Встроенный шрифт (FiraMono-subset) БЕЗ кириллицы — в HUD-текстах `Text`
  писать латиницей, иначе квадратики. (Заголовок окна — можно, рисует ОС.)
- Освещение 0.20: `DirectionalLight` в люксах, камера держит `Exposure`
  (`Exposure::from_physical_camera(...)`), тени заполняет ресурс
  `GlobalAmbientLight { color, brightness }` ( brightness ~400 нит), шероховатость
  материала — поле `perceptual_roughness` (НЕ `roughness`).
- `TextColor::srgb(...)` нет — только `TextColor::from(Color::srgb(...))`
  (просто `.into()` — неоднозначное решение типов).
- `WindowPlugin` больше НЕ ресурс: окно настраивай системой `Startup,` с
  `Query<&mut Window>` (`w.title`, `w.resolution = (1280u32, 720u32).into()`,
  `w.present_mode`).
- `Option<Comp>` внутри спавна детей (`with_children`) не проходит как Bundle —
  добавляй компонент отдельно: `let mut e = parent.spawn(t); if c { e.insert(X); }`.
- Массив не деконструируется паттерном кортежа: `let [x, y, z] = arr;`.
- `time.delta_secs()` (не `delta_seconds`).
- Панель B0001 при старте = два запроса к одному компоненту в одной системе
  (у нас так ловили трижды: `&mut Transform` рига+свет, два `&mut DirectionalLight`
  солнце+заполняющий, два `&mut Text` спидометр+часы). Правила:
  * разные маркеры `With<A>` / `With<B>` НЕ делают запросы дизъюнктными — бэви не
    знает, что сущность не может иметь оба. Добавляй `Without<...>`
    (`(With<ClockText>, Without<SpeedText>)`, `(With<Wheel>, Without<FrontPivot>)`);
  * или читай другой компонент: `&GlobalTransform` вместо `&Transform` не конфликтует;
  * или один запрос с `Or<(With<A>, With<B>)>` + `get_mut(entity)` — id светов
    держим в ресурсах `SunLightEnt`/`SkyLightEnt` (их id ловим при спавне:
    `let e = rig.spawn(...).id();` ВНУТРИ `with_children`, а `insert_resource` уже
    ПОСЛЕ блока — внутри закрытия `commands` уже занят);
  В release имена компонентов не печатаются — смотри запросы глазами.
- Запуск релизного exe напрямую: Bevy ищет `assets/` рядом с **exe**, а не с
  проектом → `Path not found` на все ассеты. Лечится `BEVY_ASSET_ROOT=<корень>`
  (в Makefile уже `export`-нут); при `cargo run` ставится сам.
- Звук: `AudioSink`/`SpatialAudioSink` — компонент на том же entity, что и
  `AudioPlayer`; чтобы крутить один луп и не трогать разовые звуки — маркер
  (`EngineLoop`/`NpcEngineSlot`). В 0.20 громкость — `Volume::Linear(x)`
  (никакого `Volume::new`), WAV из байтов — `AudioSource { bytes: wav.into() }`.
- Spatial-звук rodio затухает как 1/d² **в координатах мира**: в метрах звук
  глохнет за ~10 м. Для больших миров — `SpatialScale(0.01..0.03)`
  (панораме масштаб не мешает, убивает только дистанционное затухание).
- rodio 0.22 spatial-панорама инвертирует каналы (эмиттер слева громче в
  правом). Лечится зеркальным `SpatialListener` (уши местами) — см. car.rs.
- Spatial-слоту **обязательно** нужен `Transform`: без него bevy_audio ругается
  «Spatial AudioPlayer with no GlobalTransform», эмиттер стоит в нуле, а запрос
  с `&mut Transform` его вообще не находит (внешне — полная тишина).

## День/ночь, свет, материалы (daynight.rs)

- Солнце — рига `Transform` вокруг оси Z; направленный свет — РЕБЁНОК риги, его
  локальный поворот задан один раз (`Quat::from_rotation_arc(Vec3::Z, SUN_DIR)`),
  дальше наследует вращение. Меш солнца строится в координатах купола (центр в 0).
- Небо — 4 emissive-полосы (zenit→горизонт, `SKY_COLS`), `base_color: BLACK`,
  `cull_mode: None`, `fog_enabled: false`. Солнце на них НЕ светит: daynight просто
  множит `emissive` на «дневной» коэффициент. Так небо не темнеет дырой при уходе солнца.
- Ночной свет на асфальте: экспозиция камеры «дневная» (f/11, 1/125, ISO100), поэтому
  точечный фонарь/фара должны быть МИЛЛИОНАМИ люмен (`PointLight.intensity` ~ 9e6,
  `SpotLight` ~ 3e6), иначе дорога чёрная. `PointLight` в 0.20 не имеет `shadows_enabled`.
- `SpotLight`: `inner_angle`/`outer_angle` в РАДИАНАХ (12°/34° для фары), светит вдоль
  локального −Z — поворачивай `from_rotation_y(-90°)` под нос машины (+X) + лёгкий −X вниз.
- Пул из 8–16 точечных источников переставляется каждый кадр на ближайшие к машине
  фонарные головки (`LampSpots`); `cycle.day` (0=ночь,1=день) правит яркость.

## Стиль игры / tuning knobs (config.rs)

MAX_SPEED, ACCEL, BRAKE, DRAG, STEER_RATE — аркадная физика; CELL/FLOOR_H/STUD_* —
размер лего-кирпичей. Машинка масштабируется вместе с CELL: если менять CELL,
проверить CAR_RADIUS и дистанцию камеры.

## Итерация изменений

1. Правки в src/
2. `cargo check` (PATH-строка выше!) — исправить ошибки
3. `cargo run --release` в фоне → пользователю тест-драйв
4. Тюнинг физики/размеров — только константами из config.rs
