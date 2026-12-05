mod linalg;

use linalg::{trainer_can_see, Vec2};
use serde::{Deserialize, Serialize};
use wasm_bindgen::prelude::*;

const WIDTH: usize = 240;
const HEIGHT: usize = 160;
const BTN_UP: u8 = 1 << 0;
const BTN_DOWN: u8 = 1 << 1;
const BTN_LEFT: u8 = 1 << 2;
const BTN_RIGHT: u8 = 1 << 3;

// 0 = Rumput, 1 = Dinding, 2 = Lantai Es, 3 = Wind Zone (Arus Angin ke Kanan)
// OPSI 3: puzzle lantai es dengan rintangan dinding (proyeksi ortogonal saat menabrak).
const MAP: [[u8; 15]; 10] = [
    [1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1],
    [1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1],
    [1, 0, 1, 2, 2, 2, 2, 2, 2, 0, 0, 0, 0, 0, 1],
    [1, 0, 0, 2, 2, 1, 2, 2, 2, 0, 1, 1, 0, 0, 1],
    [1, 0, 0, 2, 2, 2, 2, 2, 2, 0, 0, 0, 0, 0, 1],
    [1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1],
    [1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1],
    [1, 0, 0, 1, 1, 0, 0, 0, 0, 0, 0, 1, 0, 0, 1],
    [1, 0, 0, 0, 0, 3, 3, 3, 3, 3, 0, 0, 0, 0, 1],
    [1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1],
];


// ---------------------------------------------------------------------------
// Sprite 16x16 (piksel-art). '.' = transparan.
// o = outline, p = pink, l = kilau, e = mata, w = kilau mata, b = pipi,
// m = mulut, r = kaki merah.  Topi polisi: n = warna topi (per Trainer),
// d = bayangan topi, g = lencana emas, k = visor hitam.
// ---------------------------------------------------------------------------
const KIRBY: [&str; 16] = [
    "................",
    ".....oooooo.....",
    "...oopppppppoo..",
    "..oppllpppppppo.",
    ".oppppppppppppo.",
    ".opppewppewpppo.",
    ".opppeeppeepppo.",
    ".opppeeppeepppo.",
    ".opbbppmmppbbpo.",
    "oppppppppppppppo",
    ".oppppppppppppo.",
    "..oppppppppppo..",
    "...ooppppppoo...",
    ".orrrrroorrrrro.",
    ".oooooo..oooooo.",
    "................",
];

// Topi polisi, ditumpuk di atas kepala Kirby ('.' = biarkan piksel Kirby)
const POLICE_HAT: [&str; 5] = [
    "....dddddddd....",
    "...dnnnnnnnnd...",
    "...dnnnggnnnd...",
    "..dnnnnggnnnnd..",
    ".kkkkkkkkkkkkkk.",
];

fn kirby_color(c: char) -> Option<[u8; 4]> {
    match c {
        'o' => Some([92, 36, 64, 255]),
        'p' => Some([255, 170, 200, 255]),
        'l' => Some([255, 218, 232, 255]),
        'e' => Some([28, 30, 90, 255]),
        'w' => Some([255, 255, 255, 255]),
        'b' => Some([255, 105, 150, 255]),
        'm' => Some([190, 40, 70, 255]),
        'r' => Some([222, 52, 84, 255]),
        _ => None,
    }
}

fn shade(c: [u8; 4], f: f32) -> [u8; 4] {
    [(c[0] as f32 * f) as u8, (c[1] as f32 * f) as u8, (c[2] as f32 * f) as u8, 255]
}

const DEFAULT_SPAWN: (f32, f32) = (32.0, 112.0);

#[allow(dead_code)]
#[derive(Serialize, Deserialize)]
pub struct SaveState {
    pub pos_x: f32,
    pub pos_y: f32,
    pub map_id: String,
}

/// NPC Trainer: patroli p1 <-> p2, arah hadap = vektor satuan arah gerak.
/// Tiap Trainer punya jangkauan (`range`) dan sudut pandang (`fov`) berbeda (Opsi 3).
struct Trainer {
    pos: Vec2,
    dir: Vec2,
    p1: Vec2,
    p2: Vec2,
    to_p2: bool,
    speed: f32,
    range: f32,
    fov: f32,
    spotted: bool,
    body: [u8; 4],
    ray: [u8; 4],
}

impl Trainer {
    fn new(p1: Vec2, p2: Vec2, speed: f32, range: f32, fov: f32, body: [u8; 4], ray: [u8; 4]) -> Self {
        // Arah awal = vektor satuan (p2 - p1)
        Self { pos: p1, dir: p2.sub(p1).normalize(), p1, p2, to_p2: true, speed, range, fov, spotted: false, body, ray }
    }

    // OPSI 2: vektor selisih + normalisasi arah gerak
    fn patrol(&mut self) {
        let target = if self.to_p2 { self.p2 } else { self.p1 };
        let to_target = target.sub(self.pos);
        if to_target.norm() < 1.5 {
            self.to_p2 = !self.to_p2;
        } else {
            self.dir = to_target.normalize();
            self.pos = self.pos.add(self.dir.scale(self.speed));
        }
    }
}

#[wasm_bindgen]
pub struct GameEngine {
    buffer: Vec<u8>,
    player_pos: Vec2,
    player_vel: Vec2,
    trainers: Vec<Trainer>,
    spotted: bool,
    input_mask: u8,
    frame: u32,
}

#[wasm_bindgen]
impl GameEngine {
    #[wasm_bindgen(constructor)]
    pub fn new(pos_x: f32, pos_y: f32) -> Self {
        // Pastikan posisi muat (dari game.db lama) tidak berada di dalam dinding peta baru
        let start = Vec2::new(pos_x, pos_y);

        let trainers = vec![
            // Trainer A: patroli horizontal baris ke-6, FOV sempit & jauh
            Trainer::new(Vec2::new(176.0, 96.0), Vec2::new(96.0, 96.0), 0.6, 72.0, 60.0, [40, 80, 220, 255], [255, 120, 120, 255]),
            // Trainer B: patroli vertikal kolom ke-13, FOV lebar & dekat
            Trainer::new(Vec2::new(208.0, 16.0), Vec2::new(208.0, 112.0), 0.5, 56.0, 100.0, [150, 60, 200, 255], [255, 170, 60, 255]),
        ];

        let mut engine = Self {
            buffer: vec![0; WIDTH * HEIGHT * 4],
            player_pos: start,
            player_vel: Vec2::new(0.0, 0.0),
            trainers,
            spotted: false,
            input_mask: 0,
            frame: 0,
        };
        if engine.hits_wall(start.x, start.y) {
            engine.player_pos = Vec2::new(DEFAULT_SPAWN.0, DEFAULT_SPAWN.1);
        }
        engine.render();
        engine
    }

    pub fn set_input(&mut self, mask: u8) {
        self.input_mask = mask;
    }

    pub fn get_buffer_ptr(&self) -> *const u8 {
        self.buffer.as_ptr()
    }

    pub fn is_spotted(&self) -> bool {
        self.spotted
    }

    pub fn get_pos_x(&self) -> f32 {
        self.player_pos.x
    }

    pub fn get_pos_y(&self) -> f32 {
        self.player_pos.y
    }

    pub fn update(&mut self) {
        self.frame = self.frame.wrapping_add(1);
        let mut input = Vec2::new(0.0, 0.0);
        if self.input_mask & BTN_UP != 0 {
            input.y -= 1.0;
        }
        if self.input_mask & BTN_DOWN != 0 {
            input.y += 1.0;
        }
        if self.input_mask & BTN_LEFT != 0 {
            input.x -= 1.0;
        }
        if self.input_mask & BTN_RIGHT != 0 {
            input.x += 1.0;
        }

        let tile = self.tile_at(self.player_pos.x + 8.0, self.player_pos.y + 8.0);
        if tile == 2 {
            // Lantai es: interpolasi momentum
            if input.norm() > 0.0 {
                let target = input.normalize().scale(1.6);
                self.player_vel = self.player_vel.add(target.sub(self.player_vel).scale(0.1));
            }
        } else {
            self.player_vel = input.normalize().scale(1.5);
        }

        // OPSI 1: Wind Zone (penjumlahan vektor gaya dorong konstan w = (0.9, 0.0))
        if tile == 3 {
            let wind_force = Vec2::new(0.9, 0.0);
            self.player_vel = self.player_vel.add(wind_force);
        }

        let mut next = self.player_pos.add(self.player_vel);
        if self.hits_wall(next.x, self.player_pos.y) {
            self.player_vel = self.player_vel.slide_along_wall(Vec2::new(1.0, 0.0));
            next.x = self.player_pos.x;
        }
        if self.hits_wall(next.x, next.y) {
            self.player_vel = self.player_vel.slide_along_wall(Vec2::new(0.0, 1.0));
            next.y = self.player_pos.y;
        }
        self.player_pos = next;

        // OPSI 2 + 3: tiap Trainer berpatroli, lalu cek deteksi dengan FOV & jangkauan masing-masing
        let player = self.player_pos;
        self.spotted = false;
        for t in self.trainers.iter_mut() {
            t.patrol();
            t.spotted = trainer_can_see(t.pos, t.dir, player, t.range, t.fov);
            self.spotted |= t.spotted;
        }
        self.render();
    }

    fn tile_at(&self, px: f32, py: f32) -> u8 {
        let tx = (px.floor() as i32).div_euclid(16).clamp(0, 14) as usize;
        let ty = (py.floor() as i32).div_euclid(16).clamp(0, 9) as usize;
        MAP[ty][tx]
    }

    fn is_solid(&self, px: f32, py: f32) -> bool {
        self.tile_at(px, py) == 1
    }

    fn hits_wall(&self, x: f32, y: f32) -> bool {
        let min_x = x + 2.0;
        let max_x = x + 13.9;
        let min_y = y + 2.0;
        let max_y = y + 13.9;
        self.is_solid(min_x, min_y)
            || self.is_solid(max_x, min_y)
            || self.is_solid(min_x, max_y)
            || self.is_solid(max_x, max_y)
    }

    fn set_px(&mut self, x: i32, y: i32, rgba: [u8; 4]) {
        if x >= 0 && x < WIDTH as i32 && y >= 0 && y < HEIGHT as i32 {
            let idx = ((y as usize) * WIDTH + (x as usize)) * 4;
            self.buffer[idx..idx + 4].copy_from_slice(&rgba);
        }
    }

    // Tekstur 16x16 per jenis tile agar mudah dibedakan
    fn draw_tile(&mut self, ox: i32, oy: i32, kind: u8, seed: usize) {
        match kind {
            1 => {
                // Dinding / rintangan: batu bata gelap dengan sisi atas terang
                self.draw_rect(ox, oy, 16, 16, [45, 90, 55, 255]);
                let mortar = [28, 60, 38, 255];
                self.draw_rect(ox, oy + 7, 16, 1, mortar);
                self.draw_rect(ox, oy + 15, 16, 1, mortar);
                self.draw_rect(ox + 7, oy, 1, 7, mortar);
                self.draw_rect(ox + 3, oy + 8, 1, 7, mortar);
                self.draw_rect(ox + 11, oy + 8, 1, 7, mortar);
                self.draw_rect(ox, oy, 16, 1, [85, 140, 95, 255]);
                self.draw_rect(ox, oy + 8, 16, 1, [70, 120, 80, 255]);
            }
            2 => {
                // Lantai es: biru muda, tepi putih, kilau diagonal
                self.draw_rect(ox, oy, 16, 16, [165, 225, 250, 255]);
                self.draw_rect(ox, oy, 16, 1, [220, 247, 255, 255]);
                self.draw_rect(ox, oy, 1, 16, [220, 247, 255, 255]);
                self.draw_rect(ox, oy + 15, 16, 1, [120, 190, 225, 255]);
                self.draw_rect(ox + 15, oy, 1, 16, [120, 190, 225, 255]);
                for i in 0..6 {
                    self.set_px(ox + 4 + i, oy + 10 - i, [255, 255, 255, 255]);
                }
                for i in 0..3 {
                    self.set_px(ox + 9 + i, oy + 13 - i, [235, 250, 255, 255]);
                }
            }
            3 => {
                // Wind zone: toska dengan panah ">" yang bergerak ke kanan (arah vektor w)
                self.draw_rect(ox, oy, 16, 16, [60, 170, 165, 255]);
                self.draw_rect(ox, oy, 16, 1, [40, 130, 130, 255]);
                self.draw_rect(ox, oy + 15, 16, 1, [40, 130, 130, 255]);
                let shift = (self.frame / 2) as i32;
                for (row, phase) in [(4, 0), (11, 8)] {
                    let ax = (shift + phase) % 16;
                    let shape: [(i32, i32); 10] = [
                        (0, 0), (1, 0), (2, 0), (3, 0), (4, 0),
                        (3, -1), (3, 1), (2, -2), (2, 2), (1, 0),
                    ];
                    for (dx, dy) in shape {
                        self.set_px(ox + (ax + dx) % 16, oy + row + dy, [225, 255, 250, 255]);
                    }
                }
            }
            _ => {
                // Rumput biasa: hijau terang dengan bilah rumput gelap
                self.draw_rect(ox, oy, 16, 16, [130, 200, 100, 255]);
                let o = (seed % 4) as i32;
                for (bx, by) in [(3, 4), (10, 2), (7, 11), (13, 9), (2, 13)] {
                    let (x, y) = (ox + (bx + o) % 15, oy + by);
                    self.set_px(x, y, [100, 172, 78, 255]);
                    self.set_px(x, y + 1, [100, 172, 78, 255]);
                }
            }
        }
    }

    fn draw_rect(&mut self, x: i32, y: i32, w: i32, h: i32, rgba: [u8; 4]) {
        for dy in 0..h {
            for dx in 0..w {
                let (px, py) = (x + dx, y + dy);
                if px >= 0 && px < WIDTH as i32 && py >= 0 && py < HEIGHT as i32 {
                    let idx = ((py as usize) * WIDTH + (px as usize)) * 4;
                    self.buffer[idx..idx + 4].copy_from_slice(&rgba);
                }
            }
        }
    }

    // Helper OPSI 4: Menggambar garis sinar vektor dari titik pusat Trainer
    fn draw_ray(&mut self, origin: Vec2, dir: Vec2, length: f32, rgba: [u8; 4]) {
        let steps = length as i32;
        for i in 0..=steps {
            let p = origin.add(dir.scale(i as f32));
            let (px, py) = (p.x.round() as i32, p.y.round() as i32);
            if px >= 0 && px < WIDTH as i32 && py >= 0 && py < HEIGHT as i32 {
                let idx = ((py as usize) * WIDTH + (px as usize)) * 4;
                self.buffer[idx..idx + 4].copy_from_slice(&rgba);
            }
        }
    }

    fn draw_kirby(&mut self, ox: i32, oy: i32, hat: Option<[u8; 4]>) {
        for (y, row) in KIRBY.iter().enumerate() {
            for (x, c) in row.chars().enumerate() {
                if let Some(rgba) = kirby_color(c) {
                    self.set_px(ox + x as i32, oy + y as i32, rgba);
                }
            }
        }
        if let Some(hat_color) = hat {
            for (y, row) in POLICE_HAT.iter().enumerate() {
                for (x, c) in row.chars().enumerate() {
                    let rgba = match c {
                        'n' => hat_color,
                        'd' => shade(hat_color, 0.55),
                        'g' => [255, 215, 60, 255],
                        'k' => [25, 25, 35, 255],
                        _ => continue,
                    };
                    self.set_px(ox + x as i32, oy + y as i32, rgba);
                }
            }
        }
    }

    fn render(&mut self) {
        for ty in 0..10 {
            for tx in 0..15 {
                self.draw_tile(tx as i32 * 16, ty as i32 * 16, MAP[ty][tx], tx + ty * 15);
            }
        }

        // OPSI 4: Visualisasi vektor arah pandang & batas kerucut FOV (+-fov/2) tiap Trainer
        for i in 0..self.trainers.len() {
            let (pos, dir, range, fov, spotted, body, ray) = {
                let t = &self.trainers[i];
                (t.pos, t.dir, t.range, t.fov, t.spotted, t.body, t.ray)
            };
            let center = Vec2::new(pos.x + 8.0, pos.y + 8.0);
            let (sin_a, cos_a) = (fov * 0.5).to_radians().sin_cos();
            let left_cone = Vec2::new(dir.x * cos_a - dir.y * sin_a, dir.x * sin_a + dir.y * cos_a);
            let right_cone = Vec2::new(dir.x * cos_a + dir.y * sin_a, -dir.x * sin_a + dir.y * cos_a);
            self.draw_ray(center, left_cone, range, ray);
            self.draw_ray(center, right_cone, range, ray);
            self.draw_ray(center, dir, range, [255, 235, 90, 255]);

            let (tx, ty) = (pos.x as i32, pos.y as i32);
            // Kirby bertopi polisi (warna topi = warna Trainer)
            self.draw_kirby(tx, ty, Some(body));

            if spotted {
                self.draw_rect(tx + 6, ty - 12, 4, 8, [255, 50, 50, 255]);
                self.draw_rect(tx + 6, ty - 2, 4, 2, [255, 50, 50, 255]);
            }
        }
        // Pemain = Kirby
        self.draw_kirby(self.player_pos.x as i32, self.player_pos.y as i32, None);
    }
}