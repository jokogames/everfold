//! The computer of Special's station: a processor of eight bits one can walk round, made of
//! nothing but the logic's blocks ([`crate::logic`]), in a hall of its own south of the platform
//! ([`crate::research`]).
//!
//! It keeps its program where it keeps its numbers: sixteen words of eight bits, each bit an
//! activator one may turn by hand. A word is an instruction (its four high bits, [`OPS`]) and the
//! number it takes (the four low ones: a word's address, but for LDI). An accumulator does the
//! sums, with a carry; what OUT sends is drawn in decimal.
//!
//! How it goes: the counter (PC) points at a word, which is read at once, as is the word that one
//! points at; the adder adds or takes away; by then what comes next waits at the door of every
//! register. A signal sent round a ring of relays in the floor takes [`RING`] ticks, long enough
//! for all that, then lets everything in at once and starts again. A register's bit is an
//! activator turned when what comes differs from what it is (XOR, then AND with that signal).

use crate::logic::{Cell, Kind};
use crate::platform::{Plan, glyph};
use crate::starter::paint::*;

/// Its instructions, by their number.
pub const OPS: [(&str, u8); 11] = [
    ("NOP", 0),
    ("LDA", 1),
    ("ADD", 2),
    ("SUB", 3),
    ("STA", 4),
    ("LDI", 5),
    ("JMP", 6),
    ("JC", 7),
    ("JZ", 8),
    ("OUT", 14),
    ("HLT", 15),
];

/// What it has in memory at first: Fibonacci's numbers up to 233, again and again.
pub const PROGRAM: [u8; 16] = [
    0x2F, // 0: ADD 15
    0x79, // 1: JC 9
    0x4F, // 2: STA 15
    0xE0, // 3: OUT
    0x2E, // 4: ADD 14
    0x79, // 5: JC 9
    0x4E, // 6: STA 14
    0xE0, // 7: OUT
    0x60, // 8: JMP 0
    0x50, // 9: LDI 0 (past 255: from the start)
    0x4F, // 10: STA 15
    0x51, // 11: LDI 1
    0x4E, // 12: STA 14
    0x67, // 13: JMP 7
    1,    // 14: a number
    0,    // 15: the one before it
];

/// Something to read, standing at a place of the hall (voxels of the platform).
pub struct Spot {
    pub at: [i32; 2],
    pub near: i32,
    pub name: [&'static str; 2],
    pub words: [&'static str; 2],
}

/// The one near, at a place of the platform (metres).
pub fn spot_at(x: f32, z: f32) -> Option<&'static Spot> {
    SPOTS.iter().find(|s| {
        let [dx, dz] = [x * 4.0 - s.at[0] as f32, z * 4.0 - s.at[1] as f32];
        dx.hypot(dz) < s.near as f32
    })
}

const MEMORY: [&str; 2] = [
    "Sixteen words, from top to bottom: 0 to 7 on one wall, 8 to 15 on the other. E turns a bit. \
     The four on the left say what to do, the four on the right with which word. 0001 LDA reads, \
     0010 ADD, 0011 SUB, 0100 STA keeps, 0101 LDI the number itself, 0110 JMP goes to, 0111 JC if \
     carry, 1000 JZ if zero, 1110 OUT shows, 1111 HLT stops.",
    "Seize mots, de haut en bas : 0 à 7 sur un mur, 8 à 15 sur l'autre. E bascule un bit. Les \
     quatre de gauche disent quoi faire, les quatre de droite avec quel mot. 0001 LDA lit, 0010 \
     ADD ajoute, 0011 SUB retire, 0100 STA range, 0101 LDI le nombre même, 0110 JMP va à, 0111 JC \
     si retenue, 1000 JZ si zéro, 1110 OUT affiche, 1111 HLT arrête.",
];

pub const SPOTS: [Spot; 3] = [
    Spot {
        at: [HALL[0], HALL[1] - DESK],
        near: 20,
        name: ["The computer's desk", "Le pupitre de l'ordinateur"],
        words: [
            "E on RUN: it counts out Fibonacci's numbers. STEP does one instruction at a time, RESET starts again. The ring of light on the floor is its clock.",
            "E sur RUN : il égrène les nombres de Fibonacci. STEP fait une instruction à la fois, RESET reprend au début. L'anneau de lumière au sol est son horloge.",
        ],
    },
    Spot {
        at: [HALL[0] + WALL - 6, HALL[1] - WALL_AT],
        near: 17,
        name: ["Memory, 0 to 7", "Mémoire, 0 à 7"],
        words: MEMORY,
    },
    Spot {
        at: [HALL[0] - WALL + 6, HALL[1] - WALL_AT],
        near: 17,
        name: ["Memory, 8 to 15", "Mémoire, 8 à 15"],
        words: MEMORY,
    },
];

/// The hall's middle and radius, voxels; how high its roof is.
pub const HALL: [i32; 2] = [0, 236];
pub const RADIUS: i32 = 64;
const ROOF: i32 = 34;
/// From here on, the hall is told in its own frame: u to the right and v toward the door, for who
/// comes in and looks ahead. The desk, the walls of memory, the wall of registers, the racks.
const DESK: i32 = 34;
const WALL: i32 = 44;
const WALL_AT: i32 = 4;
const FRONT: i32 = -26;
const RACKS: [i32; 2] = [-41, -45];
/// The relays of the ring: ticks for one instruction, but for the few it takes to start again.
const RING: usize = 24;
/// How long the display waits for its decimals, ticks.
const PATIENCE: usize = 20;

fn hall([u, y, v]: Cell) -> Cell {
    [HALL[0] - u, y, HALL[1] - v]
}

/// The desk's switches, and the activator of a bit of its memory (0 is the lowest).
pub const RUN: Cell = [HALL[0] + 14, 4, HALL[1] - DESK];
pub const STEP: Cell = [HALL[0], 4, HALL[1] - DESK];
pub const RESET: Cell = [HALL[0] - 14, 4, HALL[1] - DESK];

pub fn memory(word: usize, bit: usize) -> Cell {
    let (word, bit) = (word as i32, 7 - bit as i32);
    // (A little room between the instruction and its number.)
    let a = -8 + 2 * bit + bit / 4;
    memory_wall(word).cell(a, 16 - 2 * (word % 8), 0)
}

fn memory_wall(word: i32) -> Face {
    if word < 8 {
        Face {
            at: [-WALL, WALL_AT],
            right: [0, -1],
            back: [-1, 0],
        }
    } else {
        Face {
            at: [WALL, WALL_AT],
            right: [0, 1],
            back: [1, 0],
        }
    }
}

/// The activators on at first: its program.
pub fn loaded() -> Vec<Cell> {
    (0..16)
        .flat_map(|word| (0..8).map(move |bit| (word, bit)))
        .filter(|(word, bit)| PROGRAM[*word] >> bit & 1 == 1)
        .map(|(word, bit)| memory(word, bit))
        .collect()
}

/// A wall as one looks at it: to the right, up, and behind it.
#[derive(Clone, Copy)]
struct Face {
    at: [i32; 2],
    right: [i32; 2],
    back: [i32; 2],
}

impl Face {
    fn cell(&self, a: i32, y: i32, deep: i32) -> Cell {
        let along = |i: usize| self.at[i] + self.right[i] * a + self.back[i] * deep;
        hall([along(0), y, along(1)])
    }

    /// A dark panel, edged with light.
    fn board(&self, plan: &mut Plan, half: i32, top: i32, deep: i32, light: u8) {
        for a in -half..=half {
            for y in 0..=top {
                let paint = if a.abs() == half || y == top {
                    light
                } else if a.abs() == half - 1 || y == top - 1 || y == 0 {
                    WHITE
                } else {
                    // (Panels, a dark line between them.)
                    match (a.rem_euclid(9), y % 6) {
                        (0, _) | (_, 5) => DARK_STEEL,
                        _ => STEEL,
                    }
                };
                plan.put(self.cell(a, y, deep), paint);
            }
        }
    }

    fn write(&self, plan: &mut Plan, text: &str, a: i32, top: i32, deep: i32, paint: u8) {
        for (i, letter) in text.chars().enumerate() {
            for (row, bits) in glyph(letter).into_iter().enumerate() {
                for col in (0..3).filter(|c| bits >> (2 - c) & 1 == 1) {
                    let a = a + i as i32 * 4 + col;
                    plan.put(self.cell(a, top - row as i32, deep), paint);
                }
            }
        }
    }
}

/// Gates that need no place of their own, laid one after another on the racks.
struct Racks<'a> {
    plan: &'a mut Plan,
    next: i32,
}

impl Racks<'_> {
    const WIDE: i32 = 27;
    const HIGH: i32 = 9;

    fn face(rack: i32) -> Face {
        Face {
            at: [0, RACKS[rack as usize]],
            right: [1 - 2 * rack, 0],
            back: [0, 2 * rack - 1],
        }
    }

    fn gate(&mut self, kind: Kind, parents: &[Cell]) -> Cell {
        let (rack, k) = (
            self.next / (Self::WIDE * Self::HIGH),
            self.next % (Self::WIDE * Self::HIGH),
        );
        assert!(rack < 2, "the racks are full");
        self.next += 1;
        let (column, row) = (k / Self::HIGH, k % Self::HIGH);
        let at = Self::face(rack).cell(2 * column - Self::WIDE + 1, 17 - 2 * row, 0);
        self.plan.gate(at, kind, parents)
    }

    fn and(&mut self, parents: &[Cell]) -> Cell {
        self.gate(Kind::And, parents)
    }

    fn or(&mut self, parents: &[Cell]) -> Cell {
        self.gate(Kind::Or, parents)
    }

    fn not(&mut self, parent: Cell) -> Cell {
        self.gate(Kind::Not, &[parent])
    }

    /// Bits (the lowest first) and the NOT of each: whichever a number asks for.
    fn pairs(&mut self, bits: &[Cell]) -> Vec<[Cell; 2]> {
        bits.iter().map(|b| [self.not(*b), *b]).collect()
    }

    /// On when those bits say that number.
    fn is(&mut self, pairs: &[[Cell; 2]], number: usize) -> Cell {
        let asked: Vec<Cell> = (pairs.iter().enumerate())
            .map(|(i, p)| p[number >> i & 1])
            .collect();
        self.and(&asked)
    }

    /// What a register's bit takes to become `next` when `load` comes, and 0 when `clear` does:
    /// three gates behind it.
    fn keep(&mut self, bit: Cell, behind: [Cell; 3], next: Cell, load: Cell, clear: Cell) {
        let other = self.plan.gate(behind[0], Kind::Xor, &[next, bit]);
        let turn = self.plan.gate(behind[1], Kind::And, &[other, load]);
        let empty = self.plan.gate(behind[2], Kind::And, &[bit, clear]);
        self.plan.link(turn, bit);
        self.plan.link(empty, bit);
    }

    /// Three more for a digit from five up, as one doubles it: four bits, the lowest first, some
    /// of them never on.
    fn carry_on(&mut self, digit: [Option<Cell>; 4]) -> [Option<Cell>; 4] {
        let nots = digit.map(|b| b.map(|b| self.not(b)));
        // Each a list of what is to be on together: (bit, on).
        let sums: [&[&[(usize, bool)]]; 4] = [
            &[
                &[(0, true), (2, false), (3, false)],
                &[(0, false), (1, true), (2, true)],
                &[(0, false), (3, true)],
            ],
            &[
                &[(1, true), (2, false)],
                &[(0, true), (1, true)],
                &[(0, false), (3, true)],
            ],
            &[
                &[(0, true), (3, true)],
                &[(0, false), (1, false), (2, true)],
            ],
            &[
                &[(3, true)],
                &[(0, true), (2, true)],
                &[(1, true), (2, true)],
            ],
        ];
        sums.map(|sum| {
            let mut any = Vec::new();
            for all in sum {
                if all.iter().any(|(i, on)| *on && digit[*i].is_none()) {
                    continue;
                }
                let asked: Vec<Cell> = (all.iter())
                    .filter_map(|(i, on)| if *on { digit[*i] } else { nots[*i] })
                    .collect();
                any.push(self.and(&asked));
            }
            (!any.is_empty()).then(|| self.or(&any))
        })
    }
}

/// The hall itself: a floor like a circuit board, a low roof of glass.
fn shell(plan: &mut Plan) {
    let r = RADIUS as f32;
    let far = |u: i32, v: i32| (u as f32).hypot(v as f32);
    for u in -RADIUS..=RADIUS {
        for v in -RADIUS..=RADIUS {
            let d = far(u, v);
            if d > r {
                continue;
            }
            let ring = far(u, v - 2);
            let paint = if d > r - 2.0 {
                NEON_AMBER
            } else if d > r - 4.0 {
                WHITE
            } else if (12.0..13.0).contains(&ring)
                || (17.0..18.0).contains(&ring)
                || (u.rem_euclid(12) == 0 && v.rem_euclid(12) == 0)
            {
                CHROME
            } else if u.rem_euclid(12) == 0 || v.rem_euclid(12) == 0 {
                DEEP_BLUE
            } else if (13.0..17.0).contains(&ring) {
                GUNMETAL
            } else {
                PALE
            };
            plan.put(hall([u, -1, v]), paint);
            plan.put(hall([u, -2, v]), DARK_STEEL);
            // The roof, but where one comes in.
            for y in 0..=ROOF {
                let high = y as f32 * r / ROOF as f32;
                let next = (y + 1) as f32 * r / ROOF as f32;
                let (over, inside) = (d.hypot(next) >= r - 0.5, d.hypot(high) < r);
                let rim = d >= r - 1.5 && d.hypot(high) < r + 1.0;
                let door = v > 0 && far(u, y) < 11.5;
                if ((over && inside) || rim) && !door {
                    let node = u.rem_euclid(12) == 0 && v.rem_euclid(12) == 0;
                    let rib = u.rem_euclid(12) == 0 || v.rem_euclid(12) == 0 || y < 2;
                    plan.put(
                        hall([u, y, v]),
                        match (node, rib) {
                            (true, _) => NEON_AMBER,
                            (_, true) => WHITE,
                            _ => GLASS_TEAL,
                        },
                    );
                }
            }
        }
    }
    // Traces of light from the memory to the ring, and from the ring to the registers.
    let mut trace = |points: &[[i32; 2]], paint: u8| {
        for ends in points.windows(2) {
            let ([a, b], [c, d]) = (ends[0], ends[1]);
            let long = (c - a).abs().max((d - b).abs());
            for k in 0..=long {
                let at = [a + (c - a) * k / long.max(1), b + (d - b) * k / long.max(1)];
                if far(at[0], at[1] - 2) >= 18.0 {
                    plan.put(hall([at[0], -1, at[1]]), paint);
                }
            }
        }
    };
    for k in 0..4 {
        let step = 3 * k;
        for side in [-1, 1] {
            trace(
                &[
                    [side * (WALL - 1), 8 - step],
                    [side * (30 - step), 8 - step],
                    [side * (26 - step), 4 - step],
                    [0, 4 - step],
                ],
                NEON_CYAN,
            );
            trace(
                &[
                    [side * (3 + step), 2],
                    [side * (3 + step), -20 + k],
                    [side * (8 + 2 * step), FRONT + 1],
                ],
                if k % 2 == 0 { NEON_GREEN } else { NEON_AMBER },
            );
        }
    }
}

pub(crate) fn build(plan: &mut Plan) {
    shell(plan);

    // The desk.
    for (at, name) in [(RUN, "RUN"), (STEP, "STEP"), (RESET, "RESET")] {
        plan.switch(at[0], at[2], &[]);
        let floor = name.len() as i32 * 2;
        let (u, v) = (HALL[0] - at[0], HALL[1] - at[2]);
        for (i, letter) in name.chars().enumerate() {
            for (row, bits) in glyph(letter).into_iter().enumerate() {
                for col in (0..3).filter(|c| bits >> (2 - c) & 1 == 1) {
                    let at = [u - floor + 1 + i as i32 * 4 + col, -1, v + 4 + row as i32];
                    plan.put(hall(at), NEON_AMBER);
                }
            }
        }
    }

    // The walls: the memory's two, the registers' (three boards in one).
    for word in [0, 8] {
        let wall = memory_wall(word);
        wall.board(plan, 13, 23, 0, NEON_CYAN);
        let name = if word == 0 { "RAM 0-7" } else { "RAM 8-F" };
        wall.write(plan, name, -13, 22, 0, LIGHT);
    }
    let front = Face {
        at: [0, FRONT],
        right: [1, 0],
        back: [0, -1],
    };
    front.board(plan, 42, 22, 0, NEON_AMBER);
    for rack in 0..2 {
        let face = Racks::face(rack);
        face.board(plan, 28, 19, 1, NEON_GREEN);
    }

    let mut racks = Racks { plan, next: 0 };
    let r = &mut racks;
    // A register's bit (its activator), behind the wall at `a`, `y`, and its lamp on it.
    let shown = |r: &mut Racks, a: i32, y: i32, lit_by: Cell| {
        for a in a..a + 2 {
            for y in y..y + 3 {
                r.plan.gate(front.cell(a, y, 0), Kind::Or, &[lit_by]);
            }
        }
    };
    let register = |r: &mut Racks, a: i32, y: i32, count: i32| -> Vec<Cell> {
        (0..count)
            .map(|bit| {
                let a = a + 3 * (count - 1 - bit);
                let at = r.plan.gate(front.cell(a, y + 1, 1), Kind::Activator, &[]);
                shown(r, a, y, at);
                at
            })
            .collect()
    };
    let behind = |a: i32, y: i32, count: i32, bit: i32| {
        [2, 3, 4].map(|deep| front.cell(a + 3 * (count - 1 - bit), y + 1, deep))
    };
    let name = |r: &mut Racks, text: &str, a: i32, top: i32| {
        front.write(r.plan, text, a, top, 0, LIGHT);
    };
    let (left, right, high, low) = (-40, 17, 13, 3);
    name(r, "PC", left, high + 8);
    name(r, "C", left + 15, high + 8);
    name(r, "Z", left + 21, high + 8);
    name(r, "INS", left, low + 8);
    name(r, "ACC", right, high + 8);
    name(r, "OUT", right, low + 8);
    name(r, "ALU", -5, 5);
    let pc = register(r, left, high, 4);
    let carry = register(r, left + 15, high, 1)[0];
    let acc = register(r, right, high, 8);
    let out = register(r, right, low, 8);
    let zero = r.gate(Kind::Not, &acc);
    shown(r, left + 21, high, zero);

    // The memory: who is asked for, by the counter and by the instruction read; each word's
    // lamps at the two ends of its row.
    let bits: Vec<Vec<Cell>> = (0..16)
        .map(|w| {
            (0..8)
                .map(|b| r.plan.gate(memory(w, b), Kind::Activator, &[]))
                .collect()
        })
        .collect();
    let deep = |word: usize, bit: usize, deep: i32| {
        let [x, y, z] = memory(word, bit);
        let back = memory_wall(word as i32).back;
        [x - back[0] * deep, y, z - back[1] * deep]
    };
    let read = |r: &mut Racks, asked: &[Cell], end: i32, layer: i32| -> Vec<Cell> {
        let pairs = r.pairs(asked);
        let rows: Vec<Cell> = (0..16usize)
            .map(|word| {
                let asked: Vec<Cell> = (0..4).map(|i| pairs[i][word >> i & 1]).collect();
                let y = 16 - 2 * (word as i32 % 8);
                let at = memory_wall(word as i32).cell(end, y, 0);
                r.plan.gate(at, Kind::And, &asked)
            })
            .collect();
        let word: Vec<Cell> = (0..8)
            .map(|bit| {
                let each: Vec<Cell> = (0..16)
                    .map(|word| {
                        let parents = [rows[word], bits[word][bit]];
                        r.plan.gate(deep(word, bit, layer), Kind::And, &parents)
                    })
                    .collect();
                r.or(&each)
            })
            .collect();
        [word, rows].concat()
    };
    let program = read(r, &pc, -11, 3);
    let ins = &program[..8];
    let data = read(r, &ins[..4], 10, 4);
    let (data, rows) = data.split_at(8);
    for (bit, at) in ins.iter().enumerate() {
        shown(r, left + 3 * (7 - bit as i32), low, *at);
    }

    // What the instruction asks.
    let code = r.pairs(&ins[4..]);
    let op = |r: &mut Racks, name: &str| {
        let number = OPS.iter().find(|o| o.0 == name).map_or(0, |o| o.1);
        r.is(&code, number.into())
    };
    let [lda, add, sub, sta, ldi, jmp, jc, jz, show, halt] = [
        "LDA", "ADD", "SUB", "STA", "LDI", "JMP", "JC", "JZ", "OUT", "HLT",
    ]
    .map(|name| op(r, name));
    let going = r.not(halt);
    let sums = r.or(&[add, sub]);
    let loads = r.or(&[lda, add, sub, ldi]);

    // The ring in the floor: one signal at a time, let go when it is not halted, when RUN is on
    // or STEP is turned.
    let place = |k: usize, far: f32| {
        let turn = (k as f32 + 0.5) / RING as f32 * std::f32::consts::TAU;
        hall([
            (turn.sin() * far).round() as i32,
            -1,
            2 - (turn.cos() * far).round() as i32,
        ])
    };
    let mut ring: Vec<Cell> = Vec::new();
    for k in 0..RING {
        let before: Vec<Cell> = ring.last().copied().into_iter().collect();
        let at = r.plan.gate(place(k, 15.0), Kind::Or, &before);
        ring.push(at);
        for far in [14.0, 16.0] {
            r.plan.gate(place(k, far), Kind::Or, &[at]);
        }
    }
    let idle = r.gate(Kind::Not, &ring);
    let not_reset = r.not(RESET);
    let go = r.and(&[RUN, idle, going, not_reset]);
    let gone = r.not(go);
    let start = r.and(&[go, gone]);
    let stepped = r.or(&[STEP]);
    let step = r.gate(Kind::Xor, &[STEP, stepped]);
    let step = r.and(&[step, idle]);
    for from in [start, step] {
        r.plan.link(from, ring[0]);
        r.plan.link(from, idle);
    }
    let now = ring[RING - 1];
    // RESET waits for the end of an instruction (and for what it brought to be in its place),
    // empties the registers and lets go of itself.
    let mut quiet = idle;
    for _ in 0..4 {
        quiet = r.or(&[quiet]);
    }
    let clear = r.and(&[RESET, idle, quiet]);
    r.plan.link(clear, RESET);

    // The adder: each carry worked out from all the bits under it at once.
    let mut each = Vec::new();
    let mut made = Vec::new();
    for bit in 0..8 {
        let other = r.gate(Kind::Xor, &[data[bit], sub]);
        each.push(r.gate(Kind::Xor, &[acc[bit], other]));
        made.push(r.and(&[acc[bit], other]));
    }
    let mut carries = vec![sub];
    for bit in 0..8 {
        let mut any = vec![made[bit]];
        for from in 0..bit {
            let through = [&[made[from]], &each[from + 1..=bit]].concat();
            any.push(r.and(&through));
        }
        any.push(r.and(&[&[sub], &each[..=bit]].concat()));
        carries.push(r.or(&any));
    }
    let sum: Vec<Cell> = (0..8)
        .map(|bit| r.gate(Kind::Xor, &[each[bit], carries[bit]]))
        .collect();
    for (bit, at) in sum.iter().enumerate() {
        shown(r, -11 + 3 * (7 - bit as i32), 7, *at);
    }

    // What goes in the accumulator, the carry, the counter, what is shown, the memory.
    let load = r.and(&[loads, now]);
    for bit in 0..8 {
        let mut from = vec![r.and(&[lda, data[bit]]), r.and(&[sums, sum[bit]])];
        if bit < 4 {
            from.push(r.and(&[ldi, ins[bit]]));
        }
        let next = r.or(&from);
        r.keep(
            acc[bit],
            behind(right, high, 8, bit as i32),
            next,
            load,
            clear,
        );
    }
    let load = r.and(&[sums, now]);
    r.keep(
        carry,
        behind(left + 15, high, 1, 0),
        carries[8],
        load,
        clear,
    );

    let jumps = [r.and(&[jc, carry]), r.and(&[jz, zero]), jmp];
    let jump = r.or(&jumps);
    let stay = r.not(jump);
    let mut after = vec![r.not(pc[0])];
    after.push(r.gate(Kind::Xor, &[pc[0], pc[1]]));
    for bit in 2..4 {
        let under = r.and(&pc[..bit]);
        after.push(r.gate(Kind::Xor, &[pc[bit], under]));
    }
    let load = r.and(&[going, now]);
    for bit in 0..4 {
        let from = [r.and(&[jump, ins[bit]]), r.and(&[stay, after[bit]])];
        let next = r.or(&from);
        r.keep(
            pc[bit],
            behind(left, high, 4, bit as i32),
            next,
            load,
            clear,
        );
    }
    let sent = r.and(&[show, now]);
    for bit in 0..8 {
        let place = behind(right, low, 8, bit as i32);
        r.keep(out[bit], place, acc[bit], sent, clear);
    }
    for word in 0..16 {
        let write = r.and(&[sta, rows[word], now]);
        for bit in 0..8 {
            let at = bits[word][bit];
            let other = r.plan.gate(deep(word, bit, 1), Kind::Xor, &[acc[bit], at]);
            let turn = r.plan.gate(deep(word, bit, 2), Kind::And, &[other, write]);
            r.plan.link(turn, at);
        }
    }

    decimals(r, front, &out, sent, clear);
}

/// The number sent, in decimal: doubled bit by bit, three added to each digit from five up; kept
/// once it has settled, and drawn in segments.
fn decimals(r: &mut Racks, front: Face, out: &[Cell], sent: Cell, clear: Cell) {
    let b = |i: usize| Some(out[i]);
    let c1 = r.carry_on([b(5), b(6), b(7), None]);
    let c2 = r.carry_on([b(4), c1[0], c1[1], c1[2]]);
    let c3 = r.carry_on([b(3), c2[0], c2[1], c2[2]]);
    let c4 = r.carry_on([b(2), c3[0], c3[1], c3[2]]);
    let c5 = r.carry_on([b(1), c4[0], c4[1], c4[2]]);
    let c6 = r.carry_on([c3[3], c2[3], c1[3], None]);
    let c7 = r.carry_on([c4[3], c6[0], c6[1], c6[2]]);
    let digits = [
        [b(0), c5[0], c5[1], c5[2]],
        [c5[3], c7[0], c7[1], c7[2]],
        [c7[3], c6[3], None, None],
    ];
    let mut wait = r.or(&[sent, clear]);
    for _ in 0..PATIENCE {
        wait = r.or(&[wait]);
    }
    // Which segments, a to g, a digit leaves dark.
    const DARK: [&str; 10] = ["g", "adefg", "cf", "ef", "ade", "be", "b", "defg", "", "e"];
    let mut nothing_over = None;
    for (place, digit) in digits.into_iter().enumerate().rev() {
        let kept: Vec<Cell> = (digit.into_iter().flatten())
            .map(|next| {
                let bit = r.gate(Kind::Activator, &[]);
                let other = r.gate(Kind::Xor, &[next, bit]);
                let turn = r.and(&[other, wait]);
                r.plan.link(turn, bit);
                bit
            })
            .collect();
        let pairs = r.pairs(&kept);
        let most = if place == 2 { 3 } else { 10 };
        let says: Vec<Cell> = (0..most).map(|n| r.is(&pairs, n)).collect();
        // (No zeros before a number.)
        let blank = match (place, nothing_over) {
            (0, _) => None,
            (_, None) => Some(says[0]),
            (_, Some(over)) => Some(r.and(&[over, says[0]])),
        };
        nothing_over = blank;
        let left = -13 + 10 * (2 - place as i32);
        for (name, from, to) in [
            ('a', [1, 21], [5, 21]),
            ('b', [6, 17], [6, 20]),
            ('c', [6, 12], [6, 15]),
            ('d', [1, 11], [5, 11]),
            ('e', [0, 12], [0, 15]),
            ('f', [0, 17], [0, 20]),
            ('g', [1, 16], [5, 16]),
        ] {
            let mut dark: Vec<Cell> = (says.iter().zip(DARK))
                .filter(|(_, dark)| dark.contains(name))
                .map(|(at, _)| *at)
                .collect();
            dark.extend(blank.filter(|b| !dark.contains(b)));
            let segment = r.gate(Kind::Not, &dark);
            for a in from[0]..=to[0] {
                for y in from[1]..=to[1] {
                    r.plan
                        .gate(front.cell(left + a, y, 0), Kind::Or, &[segment]);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::logic::{Circuit, MAX_LINKS};
    use crate::platform;

    /// The computer alone, with that in its memory.
    fn computer(program: &[u8]) -> Circuit {
        let mut plan = Plan::default();
        build(&mut plan);
        let on = (0..program.len() * 8)
            .filter(|i| program[i / 8] >> (i % 8) & 1 == 1)
            .map(|i| memory(i / 8, i % 8));
        let mut circuit = Circuit::new(
            plan.voxels.iter().map(|(at, v)| (*at, *v)),
            plan.links.iter().copied(),
            on,
        );
        circuit.settle();
        circuit
    }

    fn number(c: &Circuit, bits: impl Iterator<Item = Cell>) -> u8 {
        bits.enumerate()
            .map(|(i, at)| u8::from(c.is_on(at)) << i)
            .sum()
    }

    fn front(a: i32, y: i32) -> Cell {
        hall([a, y, FRONT])
    }

    fn shown(c: &Circuit, a: i32, y: i32) -> u8 {
        number(c, (0..8).map(|bit| front(a + 3 * (7 - bit), y)))
    }

    fn out(c: &Circuit) -> u8 {
        shown(c, 17, 3)
    }

    /// What is drawn in segments.
    fn drawn(c: &Circuit) -> String {
        const LIT: [(&str, char); 11] = [
            ("abcdef", '0'),
            ("bc", '1'),
            ("abdeg", '2'),
            ("abcdg", '3'),
            ("bcfg", '4'),
            ("acdfg", '5'),
            ("acdefg", '6'),
            ("abc", '7'),
            ("abcdefg", '8'),
            ("abcdfg", '9'),
            ("", ' '),
        ];
        (0..3)
            .map(|k| {
                let left = -13 + 10 * k;
                let lit: String = [
                    ('a', 3, 21),
                    ('b', 6, 18),
                    ('c', 6, 13),
                    ('d', 3, 11),
                    ('e', 0, 13),
                    ('f', 0, 18),
                    ('g', 3, 16),
                ]
                .iter()
                .filter(|(_, a, y)| c.is_on(front(left + a, *y)))
                .map(|s| s.0)
                .collect();
                LIT.iter().find(|l| l.0 == lit).map_or('?', |l| l.1)
            })
            .collect()
    }

    /// The same program worked out here: what it sends, until it halts or for so long.
    fn expected(program: &[u8], steps: usize) -> Vec<u8> {
        let mut memory = [0u8; 16];
        memory[..program.len()].copy_from_slice(program);
        let (mut pc, mut a, mut carry, mut sent) = (0usize, 0u8, false, Vec::new());
        for _ in 0..steps {
            let (op, n) = (memory[pc] >> 4, usize::from(memory[pc] & 15));
            pc = (pc + 1) % 16;
            match op {
                1 => a = memory[n],
                2 => (a, carry) = a.overflowing_add(memory[n]),
                3 => {
                    let (left, borrow) = a.overflowing_sub(memory[n]);
                    (a, carry) = (left, !borrow);
                }
                4 => memory[n] = a,
                5 => a = n as u8,
                6 => pc = n,
                7 if carry => pc = n,
                8 if a == 0 => pc = n,
                14 => sent.push(a),
                15 => break,
                _ => {}
            }
        }
        sent
    }

    /// What it shows as it runs, each number once it stands (a change of OUT).
    fn sends(c: &mut Circuit, ticks: usize) -> Vec<u8> {
        let mut seen = vec![out(c)];
        let mut still = 0;
        for _ in 0..ticks {
            c.step();
            let now = out(c);
            still = if seen.last() == Some(&now) {
                0
            } else {
                still + 1
            };
            if still > 3 {
                seen.push(now);
                still = 0;
            }
        }
        seen
    }

    #[test]
    fn it_counts_fibonaccis_numbers_and_draws_them() {
        let mut c = computer(&PROGRAM);
        for _ in 0..100 {
            c.step();
        }
        assert_eq!((out(&c), drawn(&c).as_str()), (0, "  0"), "it waits");
        assert!(!c.busy(), "it rests");
        c.press(RUN);
        let mut wanted = expected(&PROGRAM, 300);
        wanted.dedup();
        let seen = sends(&mut c, 9_000);
        println!("{seen:?}");
        assert!(seen.len() > 26, "past 233 and again");
        assert!(wanted.starts_with(&[0, 1, 2, 3, 5, 8, 13, 21, 34, 55, 89, 144, 233, 1]));
        assert_eq!(seen[..26], wanted[..26]);
        // Each number drawn as it is, before the next.
        let mut last = (out(&c), 0);
        for _ in 0..3_000 {
            c.step();
            last = if out(&c) == last.0 {
                (last.0, last.1 + 1)
            } else {
                (out(&c), 0)
            };
            if last.1 == 40 {
                assert_eq!(drawn(&c).trim(), last.0.to_string());
            }
        }
    }

    #[test]
    fn it_does_all_its_instructions() {
        // 200 - 7 while it can: counts down, shows the rest, JZ then HLT.
        let down = [
            0x1F, 0xE0, 0x3E, 0x74, 0x60, 0x1D, 0x3D, 0x89, 0xF0, 0xE0, 0x5B, 0xE0, 0xF0, 9, 57,
            200,
        ];
        let add = [
            0x1D, 0x2E, 0xE0, 0x3F, 0xE0, 0x70, 0x5C, 0xE0, 0x00, 0xF0, 0, 0, 0, 90, 77, 168,
        ];
        for program in [down, add] {
            let mut c = computer(&program);
            c.press(RUN);
            let mut wanted = [vec![0], expected(&program, 60)].concat();
            wanted.dedup();
            let mut seen = sends(&mut c, 60 * (RING + 8));
            seen.truncate(wanted.len());
            assert_eq!(seen, wanted);
        }
    }

    /// Numbers of every kind added and taken away: the slowest carries have the time to go
    /// through, with room to spare.
    #[test]
    fn its_sums_are_right() {
        let mut seed = 12_345u32;
        let mut any = || {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            (seed >> 16) as u8
        };
        let mut pairs = vec![(255, 1), (1, 255), (0, 0), (128, 128), (85, 171), (0, 1)];
        pairs.extend((0..14).map(|_| (any(), any())));
        for (a, b) in pairs {
            for op in [2u8, 3] {
                let program = [
                    0x1E,
                    op << 4 | 15,
                    0xE0,
                    0xF0,
                    0,
                    0,
                    0,
                    0,
                    0,
                    0,
                    0,
                    0,
                    0,
                    0,
                    a,
                    b,
                ];
                let mut c = computer(&program);
                c.press(RUN);
                for _ in 0..4 * (RING + 8) {
                    c.step();
                }
                let sum = if op == 2 {
                    a.wrapping_add(b)
                } else {
                    a.wrapping_sub(b)
                };
                assert_eq!((out(&c), drawn(&c).trim()), (sum, sum.to_string().as_str()));
            }
        }
    }

    #[test]
    fn step_goes_one_by_one_and_reset_starts_again() {
        let mut c = computer(&[0x55, 0xE0, 0x53, 0xE0, 0xF0]);
        let mut steps = Vec::new();
        for _ in 0..6 {
            c.press(STEP);
            for _ in 0..60 {
                c.step();
            }
            steps.push(out(&c));
        }
        assert_eq!(steps, [0, 5, 5, 3, 3, 3]);
        // In the middle of an instruction as at rest.
        for wait in [0, 7, 23, 24, 25, 26] {
            c.press(RESET);
            for _ in 0..60 {
                c.step();
            }
            assert_eq!((out(&c), c.is_on(RESET)), (0, false), "after {wait}");
            c.press(RUN);
            for _ in 0..62 + wait {
                c.step();
            }
            assert_eq!(out(&c), 5, "after {wait}");
            c.press(RUN);
        }
    }

    /// The server stopped and started again at any moment: it goes on as if nothing had happened.
    #[test]
    fn it_goes_on_after_a_restart() {
        let mut c = computer(&PROGRAM);
        c.press(RUN);
        let mut wanted = expected(&PROGRAM, 100);
        wanted.dedup();
        for ticks in (300..420).step_by(7) {
            let mut c = c.clone();
            for _ in 0..ticks {
                c.step();
            }
            let mut again = computer(&[]);
            for at in c.latched() {
                again.press(at);
            }
            let mut plan = Plan::default();
            build(&mut plan);
            let mut again = Circuit::new(
                plan.voxels.iter().map(|(at, v)| (*at, *v)),
                plan.links.iter().copied(),
                again.latched().into_iter().map(|at| at.cell),
            );
            again.settle();
            let seen = sends(&mut again, 1_200);
            let from = wanted.iter().position(|n| *n == seen[0]).unwrap();
            assert!(seen.len() > 3);
            assert_eq!(seen[..], wanted[from..from + seen.len()], "at {ticks}");
        }
    }

    #[test]
    fn it_stands_in_the_platform_with_room_for_more_links() {
        let (voxels, links) = platform::plan();
        let mut alone = Plan::default();
        build(&mut alone);
        println!(
            "{} voxels, {} gates, {} links of {}",
            alone.voxels.len(),
            alone
                .voxels
                .values()
                .filter(|v| Kind::of(**v).is_some())
                .count(),
            alone.links.len(),
            links.len()
        );
        assert!(links.len() < MAX_LINKS - 1_500, "{}", links.len());
        assert!(alone.voxels.iter().all(|(at, v)| voxels.get(at) == Some(v)));
        assert!(
            loaded()
                .iter()
                .all(|at| Kind::of(voxels[at]) == Some(Kind::Activator))
        );
        // The desk, the ring, both walls: one walks from the platform to each.
        let free = |[u, v]: [i32; 2]| {
            let floor = voxels.contains_key(&hall([u, -1, v]));
            floor
                && (-1..=1).all(|a| {
                    (-1..=1).all(|b| (0..7).all(|y| !voxels.contains_key(&hall([u + a, y, v + b]))))
                })
        };
        let mut reached = std::collections::BTreeSet::from([[0, 100]]);
        let mut edge = vec![[0, 100]];
        while let Some([u, v]) = edge.pop() {
            for to in [[u + 1, v], [u - 1, v], [u, v + 1], [u, v - 1]] {
                if to[1] <= 110 && free(to) && reached.insert(to) {
                    edge.push(to);
                }
            }
        }
        for to in [
            [0, 30],
            [WALL - 3, WALL_AT],
            [3 - WALL, WALL_AT],
            [0, FRONT + 3],
            [0, -36],
            [0, -50],
        ] {
            assert!(reached.contains(&to), "{to:?}");
        }
    }
}
