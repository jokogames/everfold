//! Logic voxels: gates one builds with, linked parent to child, that the server works out for
//! everyone. Each logic voxel is on or off; a child looks at its parents:
//!
//! - AND is on when all its parents are (and it has some);
//! - OR, the relay, when any one of them is: it passes a signal on, to many children;
//! - NOT when none is (on by itself, unlinked);
//! - XOR when an odd number of them are;
//! - the pulse beats, a short flash every second, while any parent is on (always, unlinked);
//! - the activator is a switch: E turns it on or off, and so does each signal that comes to it
//!   (a parent's off-to-on);
//! - the pulling and the pushing lasers fire while any parent is on ([`crate::laser`]);
//! - the delay is on once a parent has been on for a second without a break;
//! - the beacon calls while any parent is on (always, unlinked);
//! - the sensors say something of where they are ([`crate::drive`]): a hold full, a ship in the
//!   hangar, something near ahead, the way to the asteroid, to the hangar, to a beacon. Linked to
//!   parents, they only look while one is on;
//! - the drives work while any parent is on, on a ship nobody pilots: thrusters, gyroscopes, the
//!   drill, the unloader;
//! - the shutter is a door: there while no parent is on, gone while one is;
//! - the weapons shoot while any parent is on, and when the pilot does ([`crate::arms`]); the way
//!   to a foe is a sensor too; shields, reactors and armour only have to be there.
//!
//! The lasers, thrusters, gyroscopes, drills, weapons, seekers and rangefinders look somewhere:
//! each has a paint for each of the six ways.
//!
//! The whole circuit moves one step a tick, ten a second, every voxel from what its parents were
//! the tick before: a signal takes a tenth of a second through each gate, and loops just beat.
//! Any other voxel may be a child too: it takes no part, and goes while its parent is on (the doors
//! of the platform's plan; players have the shutter for that, see [`may_link`]).

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::small::{Divided, Small};
use crate::world::{Id, Latch, Port};

/// The kinds, in the order of their paints.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    And,
    Or,
    Not,
    Xor,
    Pulse,
    Activator,
    Pull,
    Push,
    /// On a second after its signal.
    Delay,
    /// Called to by [`Kind::SeekBeacon`].
    Beacon,
    /// The ship's hold is full.
    Full,
    /// The ship is in the hangar.
    Dock,
    /// Empties the hold, in the hangar.
    Unload,
    /// Pushes the ship away from where it looks.
    Thruster,
    /// Turns the ship's nose to where it looks (rolls it, looking ahead or behind).
    Gyro,
    /// Mines the asteroid it looks at.
    Drill,
    /// On while the way to the asteroid goes where it looks.
    SeekRock,
    /// On while the way home, to the hangar, goes where it looks.
    SeekHome,
    /// On while the nearest beacon calling is where it looks.
    SeekBeacon,
    /// On while something is near where it looks.
    Range,
    /// A door: gone while its signal is on.
    Shutter,
    /// A whole region in a block ([`crate::world`]).
    World,
    /// Shoots bolts where it looks ([`crate::arms`]).
    Cannon,
    /// Burns what it looks at with a beam.
    Lance,
    /// Sends missiles after what the ship aims at.
    Launcher,
    /// On while the way to the nearest foe goes where it looks.
    SeekFoe,
    /// Shoots by itself at the foes about, any way.
    Turret,
    /// Makes the ship's shield stronger.
    Shield,
    /// Gives its weapons energy.
    Reactor,
    /// Makes its hull hold longer.
    Armour,
    /// Makes room in the ship's hold ([`crate::balance`]).
    Crate,
}

pub const KINDS: [Kind; 31] = [
    Kind::And,
    Kind::Or,
    Kind::Not,
    Kind::Xor,
    Kind::Pulse,
    Kind::Activator,
    Kind::Pull,
    Kind::Push,
    Kind::Delay,
    Kind::Beacon,
    Kind::Full,
    Kind::Dock,
    Kind::Unload,
    Kind::Thruster,
    Kind::Gyro,
    Kind::Drill,
    Kind::SeekRock,
    Kind::SeekHome,
    Kind::SeekBeacon,
    Kind::Range,
    Kind::Shutter,
    Kind::World,
    Kind::Cannon,
    Kind::Lance,
    Kind::Launcher,
    Kind::SeekFoe,
    Kind::Turret,
    Kind::Shield,
    Kind::Reactor,
    Kind::Armour,
    Kind::Crate,
];

/// The paint of the first kind; the others follow. A paint is what voxel edits keep: kinds are
/// only ever added in new runs at the end.
pub const FIRST: u8 = 50;

/// Kinds that follow each other, their paints together: all of them off, then all of them on;
/// those that look somewhere have a paint for each way ([`WAYS`]).
struct Run {
    paint: u8,
    kind: u8,
    kinds: u8,
    ways: u8,
}

impl Run {
    /// How many paints it has off; as many follow, on.
    const fn off(&self) -> u8 {
        self.kinds * self.ways
    }

    const fn end(&self) -> u8 {
        self.paint + 2 * self.off()
    }
}

const fn run(paint: u8, kind: u8, kinds: u8, ways: u8) -> Run {
    Run {
        paint,
        kind,
        kinds,
        ways,
    }
}

const RUNS: [Run; 9] = [
    run(FIRST, 0, 6, 1),
    run(62, 6, 2, 6),
    run(86, 8, 5, 1),
    run(96, 13, 7, 6),
    run(180, 20, 1, 1),
    run(182, 21, 1, 1),
    run(184, 22, 4, 6),
    run(232, 26, 4, 1),
    run(240, 30, 1, 1),
];

/// The last paint of all.
pub const LAST: u8 = RUNS[8].end() - 1;

fn run_of(paint: u8) -> Option<&'static Run> {
    RUNS.iter().find(|r| (r.paint..r.end()).contains(&paint))
}

/// The ways a block may look, in the order of its paints.
pub const WAYS: [Cell; 6] = [
    [-1, 0, 0],
    [1, 0, 0],
    [0, -1, 0],
    [0, 1, 0],
    [0, 0, -1],
    [0, 0, 1],
];
/// Up: the way of a block nobody has placed yet.
const UP: u8 = 3;

/// Ticks a second.
pub const RATE: f64 = 10.0;
/// A pulse's beat, ticks, and how long it is on.
const BEAT: u64 = 10;
const FLASH: u64 = 2;
/// What a delay waits, ticks.
const DELAY: u64 = 10;

/// Links one voxel may have at most, both ways, and in one grid.
pub const MAX_LINKS_EACH: usize = 64;
pub const MAX_LINKS: usize = 8_192;
/// How far apart, in voxels, two linked voxels may be.
pub const LINK_REACH: i32 = 256;

pub type Cell = [i32; 3];

/// Where a block is: a whole cell, or part of one ([`crate::small`]). Told and kept as three
/// numbers, or seven: its grain and where it is in its cell follow; or eight, for a port of a
/// block that holds a world ([`crate::world`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Spot {
    pub cell: Cell,
    pub small: Small,
    /// Which port of it; 0, the block itself.
    pub port: u8,
}

impl From<Cell> for Spot {
    fn from(cell: Cell) -> Self {
        Spot::new(cell, Small::WHOLE)
    }
}

impl PartialEq<Cell> for Spot {
    fn eq(&self, cell: &Cell) -> bool {
        self.cell == *cell && self.is_whole() && self.port == 0
    }
}

impl Spot {
    pub fn new(cell: Cell, small: Small) -> Self {
        Spot {
            cell,
            small,
            port: 0,
        }
    }

    /// The block it is a port of.
    pub fn block(self) -> Self {
        Spot { port: 0, ..self }
    }

    pub fn is_whole(&self) -> bool {
        self.small.grain == 0
    }

    /// Its middle, in cells.
    pub fn middle(&self) -> [f32; 3] {
        let (corner, side) = self.small.corner();
        [0, 1, 2].map(|k| self.cell[k] as f32 + corner[k] + side / 2.0)
    }
}

impl Serialize for Spot {
    fn serialize<S: Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        let [x, y, z] = self.cell;
        let [a, b, c] = self.small.at.map(i32::from);
        let grain = i32::from(self.small.grain);
        match (grain, i32::from(self.port)) {
            (0, 0) => self.cell.serialize(to),
            (_, 0) => [x, y, z, grain, a, b, c].serialize(to),
            (_, port) => [x, y, z, grain, a, b, c, port].serialize(to),
        }
    }
}

impl<'de> Deserialize<'de> for Spot {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        let numbers = Vec::<i32>::deserialize(from)?;
        let (numbers, port) = match numbers[..] {
            [.., port] if numbers.len() == 8 => (&numbers[..7], u8::try_from(port).ok()),
            _ => (&numbers[..], Some(0)),
        };
        let spot = match *numbers {
            [x, y, z] => Some(Spot::from([x, y, z])),
            [x, y, z, grain, a, b, c] => {
                let part = |n: i32| u16::try_from(n).ok();
                let small = u8::try_from(grain).ok().and_then(|grain| {
                    Some(Small {
                        grain,
                        at: [part(a)?, part(b)?, part(c)?],
                    })
                });
                small
                    .filter(Small::is_sane)
                    .map(|small| Spot::new([x, y, z], small))
            }
            _ => None,
        };
        let spot = spot.zip(port).map(|(spot, port)| Spot { port, ..spot });
        spot.ok_or_else(|| serde::de::Error::custom("no place of a block"))
    }
}

impl Kind {
    /// Its place among [`KINDS`].
    pub fn index(self) -> usize {
        KINDS.iter().position(|k| *k == self).unwrap_or(0)
    }

    pub fn paint(self) -> u8 {
        let i = self.index() as u8;
        RUNS.iter()
            .find(|r| (r.kind..r.kind + r.kinds).contains(&i))
            .map_or(FIRST, |r| {
                r.paint + (i - r.kind) * r.ways + if r.ways > 1 { UP } else { 0 }
            })
    }

    /// Its paint, looking that way.
    pub fn facing(self, way: Cell) -> u8 {
        turned(self.paint(), way)
    }

    /// The kind a paint is, its look on as well.
    pub fn of(paint: u8) -> Option<Kind> {
        let r = run_of(paint)?;
        let i = (paint - r.paint) % r.off() / r.ways;
        KINDS.get((r.kind + i) as usize).copied()
    }

    /// Whether it says something of where it is rather than of its parents.
    pub fn is_sensor(self) -> bool {
        matches!(
            self,
            Kind::Full
                | Kind::Dock
                | Kind::SeekRock
                | Kind::SeekHome
                | Kind::SeekBeacon
                | Kind::Range
                | Kind::SeekFoe
        )
    }

    /// Whether it makes the ship it is on do something.
    pub fn is_drive(self) -> bool {
        matches!(
            self,
            Kind::Unload | Kind::Thruster | Kind::Gyro | Kind::Drill
        )
    }

    /// Whether it is a weapon: it shoots while it is on, or when the pilot does.
    pub fn is_weapon(self) -> bool {
        matches!(
            self,
            Kind::Cannon | Kind::Lance | Kind::Launcher | Kind::Turret
        )
    }

    /// Whether it only has to be there to count: nothing turns it on.
    pub fn is_fitting(self) -> bool {
        matches!(
            self,
            Kind::Shield | Kind::Reactor | Kind::Armour | Kind::Crate
        )
    }

    /// Whether light goes out of it while it is on: the lasers, the drill, the thrusters.
    pub fn shines(self) -> bool {
        self.is_laser() || matches!(self, Kind::Drill | Kind::Thruster)
    }

    /// Whether what it says is worth passing on: a gate, a switch or a sensor does; a laser, a
    /// drive, a beacon or a shutter only does what it is told.
    pub fn speaks(self) -> bool {
        !self.is_laser()
            && !self.is_drive()
            && !self.is_weapon()
            && !self.is_fitting()
            && !matches!(self, Kind::Beacon | Kind::Shutter)
    }

    /// Whether it may be smaller than a cell: what only works on signals. What acts on the world,
    /// or looks at it, keeps its size.
    pub fn may_be_small(self) -> bool {
        matches!(
            self,
            Kind::And
                | Kind::Or
                | Kind::Not
                | Kind::Xor
                | Kind::Pulse
                | Kind::Activator
                | Kind::Delay
                | Kind::World
        )
    }

    pub fn is_laser(self) -> bool {
        matches!(self, Kind::Pull | Kind::Push)
    }

    pub fn name(self, french: bool) -> &'static str {
        match (self, french) {
            (Kind::And, false) => "AND gate",
            (Kind::And, true) => "Porte ET",
            (Kind::Or, false) => "OR gate, relay",
            (Kind::Or, true) => "Porte OU, relais",
            (Kind::Not, false) => "NOT gate",
            (Kind::Not, true) => "Porte NON",
            (Kind::Xor, false) => "XOR gate",
            (Kind::Xor, true) => "Porte OU exclusif",
            (Kind::Pulse, false) => "Pulse",
            (Kind::Pulse, true) => "Impulsion",
            (Kind::Activator, false) => "Activator (E)",
            (Kind::Activator, true) => "Activateur (E)",
            (Kind::Pull, false) => "Pulling laser",
            (Kind::Pull, true) => "Laser tracteur",
            (Kind::Push, false) => "Pushing laser",
            (Kind::Push, true) => "Laser répulseur",
            (Kind::Delay, false) => "Delay (1 s)",
            (Kind::Delay, true) => "Minuterie (1 s)",
            (Kind::Beacon, false) => "Beacon",
            (Kind::Beacon, true) => "Balise",
            (Kind::Full, false) => "Sensor: hold full",
            (Kind::Full, true) => "Capteur : soute pleine",
            (Kind::Dock, false) => "Sensor: in the hangar",
            (Kind::Dock, true) => "Capteur : au hangar",
            (Kind::Unload, false) => "Unloader",
            (Kind::Unload, true) => "Déchargeur",
            (Kind::Thruster, false) => "Thruster",
            (Kind::Thruster, true) => "Propulseur",
            (Kind::Gyro, false) => "Gyroscope",
            (Kind::Gyro, true) => "Gyroscope",
            (Kind::Drill, false) => "Mining laser",
            (Kind::Drill, true) => "Laser de minage",
            (Kind::SeekRock, false) => "Sensor: way to the asteroid",
            (Kind::SeekRock, true) => "Capteur : cap astéroïde",
            (Kind::SeekHome, false) => "Sensor: way to the hangar",
            (Kind::SeekHome, true) => "Capteur : cap hangar",
            (Kind::SeekBeacon, false) => "Sensor: way to a beacon",
            (Kind::SeekBeacon, true) => "Capteur : cap balise",
            (Kind::Range, false) => "Sensor: obstacle",
            (Kind::Range, true) => "Capteur : obstacle",
            (Kind::Shutter, false) => "Shutter",
            (Kind::Shutter, true) => "Volet",
            (Kind::World, false) => "World in a block",
            (Kind::World, true) => "Monde en bloc",
            (Kind::Cannon, false) => "Cannon",
            (Kind::Cannon, true) => "Canon",
            (Kind::Lance, false) => "Burning lance",
            (Kind::Lance, true) => "Lance ardente",
            (Kind::Launcher, false) => "Missile launcher",
            (Kind::Launcher, true) => "Lance-missiles",
            (Kind::SeekFoe, false) => "Sensor: way to a foe",
            (Kind::SeekFoe, true) => "Capteur : cap ennemi",
            (Kind::Turret, false) => "Turret",
            (Kind::Turret, true) => "Tourelle",
            (Kind::Shield, false) => "Shield",
            (Kind::Shield, true) => "Bouclier",
            (Kind::Reactor, false) => "Reactor",
            (Kind::Reactor, true) => "Réacteur",
            (Kind::Armour, false) => "Armour",
            (Kind::Armour, true) => "Blindage",
            (Kind::Crate, false) => "Cargo hold",
            (Kind::Crate, true) => "Soute",
        }
    }
}

/// Whether a link from one voxel to another means something: from what gives a signal, to what
/// heeds one. (The platform's own doors are plain voxels linked: those are its plan's, nobody
/// makes others by hand.)
pub fn may_link(from: u8, to: u8) -> bool {
    Kind::of(from).is_some_and(Kind::speaks) && Kind::of(to).is_some_and(|k| !k.is_fitting())
}

/// Whether a paint is a look on.
pub fn is_lit(paint: u8) -> bool {
    run_of(paint).is_some_and(|r| paint - r.paint >= r.off())
}

/// The way a block looks, if it looks somewhere.
pub fn way_of(paint: u8) -> Option<Cell> {
    let r = run_of(paint).filter(|r| r.ways > 1)?;
    Some(WAYS[((paint - r.paint) % r.ways) as usize])
}

/// A paint turned to look that way when it looks somewhere; as it is otherwise.
pub fn turned(paint: u8, way: Cell) -> u8 {
    let to = WAYS.iter().position(|w| *w == way);
    match (run_of(paint).filter(|r| r.ways > 1), to) {
        (Some(r), Some(to)) => paint - (paint - r.paint) % r.ways + to as u8,
        _ => paint,
    }
}

/// The paint a voxel of that paint is set, off: its look on taken back to its kind's (it still
/// looks the same way).
pub fn unlit(paint: u8) -> u8 {
    match run_of(paint) {
        Some(r) if paint - r.paint >= r.off() => paint - r.off(),
        _ => paint,
    }
}

/// The paint it is drawn with, on or off.
pub fn look(paint: u8, on: bool) -> u8 {
    let off = unlit(paint);
    match run_of(off) {
        Some(r) if on => off + r.off(),
        _ => off,
    }
}

/// A grid's logic: its gates, their links, what is on.
#[derive(Clone, Debug, Default)]
pub struct Circuit {
    kinds: BTreeMap<Spot, Kind>,
    /// Parent to children, and back.
    children: BTreeMap<Spot, BTreeSet<Spot>>,
    parents: BTreeMap<Spot, BTreeSet<Spot>>,
    on: BTreeSet<Spot>,
    /// What is to be looked at next tick: the children of what changed.
    pending: BTreeSet<Spot>,
    /// The activators whose parents were on when last looked at.
    armed: BTreeSet<Spot>,
    /// The sensors that see what they look for, whether or not they are asked to look.
    sensed: BTreeSet<Spot>,
    /// Since when (tick) the signal of each delay has come.
    since: BTreeMap<Spot, u64>,
    /// Turned by hand since the last tick: to be told with it.
    pressed: Vec<(Spot, bool)>,
    tick: u64,
    /// Finding its state again: no activator turns.
    settling: bool,
    /// The pulses, which beat without being told.
    pulses: BTreeSet<Spot>,
    /// The blocks that hold a world, and the ports of them all: whether each says something out.
    chips: BTreeMap<Spot, Chip>,
    ports: BTreeMap<Spot, bool>,
    /// What those of its gates that are ports are told from outside.
    outside: BTreeMap<Spot, bool>,
    /// Whether an activator turned, here or in a block: there is something new to keep.
    turned: bool,
}

/// A circuit in a block of another.
#[derive(Debug, Clone, Default)]
struct Chip {
    world: Id,
    circuit: Circuit,
    /// The gate of each port, the first of them numbered 1; and back, for those that say.
    gates: Vec<Spot>,
    exits: BTreeMap<Spot, u8>,
}

impl Circuit {
    /// From a grid's voxels, its links and the activators that were on.
    pub fn new(
        voxels: impl IntoIterator<Item = (Cell, u8)>,
        links: impl IntoIterator<Item = (Cell, Cell)>,
        on: impl IntoIterator<Item = Cell>,
    ) -> Self {
        let mut circuit = Circuit::default();
        for (at, paint) in voxels {
            circuit.set(at, paint);
        }
        for (from, to) in links {
            circuit.link(from, to);
        }
        for at in on {
            let at = Spot::from(at);
            if circuit.kinds.get(&at) == Some(&Kind::Activator) {
                circuit.on.insert(at);
            }
        }
        circuit.pending.extend(circuit.kinds.keys().copied());
        circuit
    }

    /// The same for a grid that may have small ones, as it was kept.
    pub fn read(
        voxels: impl IntoIterator<Item = (Cell, u8)>,
        small: &Divided,
        links: &[(Spot, Spot)],
        on: &[Spot],
    ) -> Self {
        let mut circuit = Circuit::new(voxels, [], []);
        for (at, paint) in small.gates() {
            circuit.set(at, paint);
        }
        for (from, to) in links {
            circuit.link(*from, *to);
        }
        for at in on {
            if circuit.kinds.get(at) == Some(&Kind::Activator) {
                circuit.on.insert(*at);
            }
        }
        circuit.pending.extend(circuit.kinds.keys().copied());
        circuit
    }

    /// Its gates brought to what its activators say, none of these turning: for a circuit built
    /// or read again, whose signals are not to be taken for new ones.
    pub fn settle(&mut self) {
        self.settling = true;
        for _ in 0..64 {
            if !self.waits() {
                break;
            }
            self.step();
        }
        self.settling = false;
    }

    /// Whether something in it is yet to answer.
    fn waits(&self) -> bool {
        !self.pending.is_empty() || self.chips.values().any(|c| c.circuit.waits())
    }

    /// A block that holds a world set: its circuit, and its ports, to link then.
    pub fn put(&mut self, at: Spot, world: Id, circuit: Circuit, ports: &[Port]) {
        self.set(at, 0);
        self.set(at, Kind::World.paint());
        let mut chip = Chip {
            world,
            circuit,
            ..Chip::default()
        };
        for (port, number) in ports.iter().zip(1..=u8::MAX) {
            let spot = Spot { port: number, ..at };
            self.ports.insert(spot, port.out);
            chip.gates.push(port.at);
            if port.out {
                chip.exits.insert(port.at, number);
                if chip.circuit.on.contains(&port.at) {
                    self.on.insert(spot);
                }
            }
        }
        self.chips.insert(at, chip);
    }

    /// The blocks in it that hold a world, and which.
    pub fn blocks(&self) -> Vec<(Spot, Id)> {
        self.chips.iter().map(|(at, c)| (*at, c.world)).collect()
    }

    /// Its gates, and those of the blocks in it.
    pub fn gates(&self) -> usize {
        let within = self.chips.values().map(|c| c.circuit.gates());
        self.kinds.len() + within.sum::<usize>()
    }

    /// What is kept of its state.
    pub fn latch(&self) -> Latch {
        Latch {
            on: self.latched(),
            within: (self.chips.iter())
                .map(|(at, chip)| (*at, chip.circuit.latch()))
                .filter(|(_, latch)| !latch.is_empty())
                .collect(),
        }
    }

    /// Whether a link may start there: a gate, or a port that says something.
    fn starts(&self, at: &Spot) -> bool {
        match self.ports.get(at) {
            Some(out) => *out,
            None => self.kinds.get(at).is_some_and(|k| *k != Kind::World) && at.port == 0,
        }
    }

    /// Whether one may end there.
    fn ends(&self, at: &Spot) -> bool {
        match self.ports.get(at) {
            Some(out) => !out,
            None => self.kinds.get(at) != Some(&Kind::World) && at.port == 0,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.kinds.is_empty() && self.children.is_empty()
    }

    pub fn kind(&self, at: impl Into<Spot>) -> Option<Kind> {
        self.kinds.get(&at.into()).copied()
    }

    pub fn is_on(&self, at: impl Into<Spot>) -> bool {
        self.on.contains(&at.into())
    }

    /// The lasers firing (whole cells, as all that acts on the world).
    pub fn firing(&self) -> impl Iterator<Item = Cell> + '_ {
        self.on
            .iter()
            .filter(|at| self.kinds.get(*at).is_some_and(|k| k.is_laser()))
            .map(|at| at.cell)
    }

    /// The gates on that are of such a kind.
    pub fn working(&self, of: impl Fn(Kind) -> bool) -> impl Iterator<Item = (Cell, Kind)> {
        self.on.iter().filter_map(move |at| {
            let kind = *self.kinds.get(at)?;
            of(kind).then_some((at.cell, kind))
        })
    }

    /// Whether it has a gate of such a kind.
    pub fn has(&self, of: impl Fn(Kind) -> bool) -> bool {
        self.kinds.values().any(|k| of(*k))
    }

    /// The sensors asked to look: unlinked, or with a parent on.
    pub fn sensors(&self) -> impl Iterator<Item = (Cell, Kind)> + '_ {
        self.kinds
            .iter()
            .filter(|(at, k)| k.is_sensor() && self.asked(**at))
            .map(|(at, k)| (at.cell, *k))
    }

    /// Whether a block is told to work: it has no parent, or one that is on.
    pub fn asked(&self, at: Spot) -> bool {
        self.parents
            .get(&at)
            .is_none_or(|p| p.iter().any(|p| self.on.contains(p)))
    }

    /// What a sensor sees now.
    pub fn sense(&mut self, at: Cell, sees: bool) {
        let at = Spot::from(at);
        let changed = if sees {
            self.sensed.insert(at)
        } else {
            self.sensed.remove(&at)
        };
        if changed {
            self.pending.insert(at);
        }
    }

    /// Every voxel on, plain children included.
    pub fn lit(&self) -> Vec<Spot> {
        self.on.iter().copied().collect()
    }

    /// The activators on: what is kept.
    pub fn latched(&self) -> Vec<Spot> {
        self.on
            .iter()
            .filter(|at| self.kinds.get(*at) == Some(&Kind::Activator))
            .copied()
            .collect()
    }

    pub fn links(&self) -> Vec<(Spot, Spot)> {
        self.children
            .iter()
            .flat_map(|(from, to)| to.iter().map(|to| (*from, *to)))
            .collect()
    }

    pub fn linked(&self, from: impl Into<Spot>, to: impl Into<Spot>) -> bool {
        let to = to.into();
        self.children
            .get(&from.into())
            .is_some_and(|c| c.contains(&to))
    }

    fn link_count(&self) -> usize {
        self.children.values().map(BTreeSet::len).sum()
    }

    /// A voxel set (air is 0): a gate comes or goes, and its links with it when it is no longer
    /// anything. The small ones where it is go too.
    pub fn set(&mut self, at: impl Into<Spot>, paint: u8) {
        let at = at.into();
        let last = Small {
            grain: u8::MAX,
            at: [u16::MAX; 3],
        };
        let cell = at.cell;
        let here = Spot::from(cell)..=Spot {
            cell,
            small: last,
            port: u8::MAX,
        };
        let gone: Vec<Spot> = self
            .kinds
            .range(here)
            .map(|(other, _)| *other)
            .filter(|other| *other != at && other.small.meets(&at.small))
            .collect();
        for other in gone {
            self.set_one(other, 0);
        }
        self.set_one(at, paint);
    }

    fn set_one(&mut self, at: Spot, paint: u8) {
        // (Set again as it was: nothing of a world changes.)
        if self.kinds.get(&at) == Some(&Kind::World) && Kind::of(paint) != Some(Kind::World) {
            self.chips.remove(&at);
            let ports = Spot { port: 1, ..at }..=Spot {
                port: u8::MAX,
                ..at
            };
            let ports: Vec<Spot> = self.ports.range(ports).map(|(p, _)| *p).collect();
            for port in ports {
                self.ports.remove(&port);
                self.forget(port);
            }
        }
        self.pulses.remove(&at);
        if Kind::of(paint) == Some(Kind::Pulse) {
            self.pulses.insert(at);
        }
        match Kind::of(paint) {
            Some(kind) => {
                if self.kinds.insert(at, kind) != Some(kind) {
                    self.on.remove(&at);
                    self.sensed.remove(&at);
                    self.since.remove(&at);
                    self.wake_children(at);
                    self.pending.insert(at);
                }
            }
            None => {
                if self.kinds.remove(&at).is_some() {
                    self.on.remove(&at);
                    self.sensed.remove(&at);
                    self.since.remove(&at);
                    self.wake_children(at);
                    for child in self.children.remove(&at).unwrap_or_default() {
                        self.unlink_parent(at, child);
                    }
                }
                if paint == 0 {
                    self.forget(at);
                }
            }
        }
    }

    /// All its links gone, and what it was with them.
    fn forget(&mut self, at: Spot) {
        for child in self.children.remove(&at).unwrap_or_default() {
            self.unlink_parent(at, child);
        }
        for parent in self.parents.remove(&at).unwrap_or_default() {
            if let Some(c) = self.children.get_mut(&parent) {
                c.remove(&at);
                if c.is_empty() {
                    self.children.remove(&parent);
                }
            }
        }
        self.on.remove(&at);
        self.pending.remove(&at);
    }

    fn unlink_parent(&mut self, parent: Spot, child: Spot) {
        if let Some(p) = self.parents.get_mut(&child) {
            p.remove(&parent);
            if p.is_empty() {
                self.parents.remove(&child);
            }
        }
        self.pending.insert(child);
    }

    /// A link from a gate to another voxel, or taken away if it was there. Whether it is there
    /// now, or `None` when it cannot be (no gate at its start, too far, too many).
    pub fn link(&mut self, from: impl Into<Spot>, to: impl Into<Spot>) -> Option<bool> {
        let (from, to) = (from.into(), to.into());
        let far = (0..3)
            .map(|i| (from.cell[i] - to.cell[i]).abs())
            .max()
            .unwrap_or(0);
        if from == to || !self.starts(&from) || !self.ends(&to) || far > LINK_REACH {
            return None;
        }
        if self.children.get(&from).is_some_and(|c| c.contains(&to)) {
            if let Some(c) = self.children.get_mut(&from) {
                c.remove(&to);
                if c.is_empty() {
                    self.children.remove(&from);
                }
            }
            self.unlink_parent(from, to);
            return Some(false);
        }
        let crowded = |map: &BTreeMap<Spot, BTreeSet<Spot>>, at: &Spot| {
            map.get(at).is_some_and(|s| s.len() >= MAX_LINKS_EACH)
        };
        if crowded(&self.children, &from)
            || crowded(&self.parents, &to)
            || self.link_count() >= MAX_LINKS
        {
            return None;
        }
        self.children.entry(from).or_default().insert(to);
        self.parents.entry(to).or_default().insert(from);
        self.pending.insert(to);
        Some(true)
    }

    /// E on an activator: it turns. Whether it was one.
    pub fn press(&mut self, at: impl Into<Spot>) -> bool {
        let at = at.into();
        // (On a port: the one in there.)
        if at.port > 0 {
            let chip = self.chips.get_mut(&at.block());
            return chip.is_some_and(|chip| {
                let gate = chip.gates.get(usize::from(at.port) - 1).copied();
                gate.is_some_and(|gate| chip.circuit.press(gate))
            });
        }
        if self.kinds.get(&at) != Some(&Kind::Activator) {
            return false;
        }
        let on = !self.on.remove(&at);
        if on {
            self.on.insert(at);
        }
        self.pressed.push((at, on));
        self.wake_children(at);
        true
    }

    fn wake_children(&mut self, at: Spot) {
        if let Some(children) = self.children.get(&at) {
            self.pending.extend(children.iter().copied());
        }
    }

    /// Whether an activator turned since this was last asked, in it or in its blocks.
    pub fn take_turned(&mut self) -> bool {
        std::mem::take(&mut self.turned)
    }

    /// Whether a step could change anything.
    pub fn busy(&self) -> bool {
        !self.pending.is_empty()
            || !self.pressed.is_empty()
            || !self.pulses.is_empty()
            || self.chips.values().any(|c| c.circuit.busy())
    }

    /// One tick: what turned on or off, each voxel with its state now. Every voxel looked at
    /// goes by what its parents were the tick before.
    pub fn step(&mut self) -> Vec<(Spot, bool)> {
        self.tick += 1;
        let phase = self.tick % BEAT;
        let beat = phase >= BEAT - FLASH;
        let mut todo: BTreeSet<Spot> = std::mem::take(&mut self.pending);
        if phase == 0 || phase == BEAT - FLASH {
            todo.extend(self.pulses.iter().copied());
        }
        let mut changed = Vec::new();
        let pressed = std::mem::take(&mut self.pressed);
        // The delays still counting: looked at again.
        let mut counting = Vec::new();
        for at in todo {
            let parents = self.parents.get(&at);
            let mut count = parents.map_or(0, BTreeSet::len);
            let mut lit = parents.map_or(0, |p| p.iter().filter(|p| self.on.contains(*p)).count());
            // (What it is told from outside the block it is in: one parent more.)
            if let Some(told) = self.outside.get(&at) {
                count += 1;
                lit += usize::from(*told);
            }
            match self.ports.get(&at) {
                // (It says what its gate does, whatever happens round it.)
                Some(true) => continue,
                Some(false) => {
                    if let Some(chip) = self.chips.get_mut(&at.block()) {
                        chip.told(at.port, (count > 0).then_some(lit > 0));
                    }
                }
                None => {}
            }
            let was = self.on.contains(&at);
            let now = match self.kinds.get(&at) {
                Some(Kind::And) => count > 0 && lit == count,
                Some(
                    Kind::Or
                    | Kind::Pull
                    | Kind::Push
                    | Kind::Thruster
                    | Kind::Gyro
                    | Kind::Drill
                    | Kind::Unload
                    | Kind::Shutter
                    | Kind::Cannon
                    | Kind::Lance
                    | Kind::Launcher
                    | Kind::Turret,
                ) => lit > 0,
                Some(Kind::Beacon) => count == 0 || lit > 0,
                Some(
                    Kind::Full
                    | Kind::Dock
                    | Kind::SeekRock
                    | Kind::SeekHome
                    | Kind::SeekBeacon
                    | Kind::Range
                    | Kind::SeekFoe,
                ) => (count == 0 || lit > 0) && self.sensed.contains(&at),
                Some(Kind::Delay) if lit > 0 => {
                    let since = *self.since.entry(at).or_insert(self.tick);
                    let done = self.tick - since >= DELAY;
                    if !done {
                        counting.push(at);
                    }
                    done
                }
                Some(Kind::Delay) => {
                    self.since.remove(&at);
                    false
                }
                Some(Kind::Not) => lit == 0,
                Some(Kind::Xor) => lit % 2 == 1,
                Some(Kind::Pulse) => (count == 0 || lit > 0) && beat,
                Some(Kind::Activator) => {
                    // A signal coming turns it; one going does nothing.
                    let coming = lit > 0 && !self.armed.contains(&at);
                    if lit > 0 {
                        self.armed.insert(at);
                    } else {
                        self.armed.remove(&at);
                    }
                    was ^ (coming && !self.settling)
                }
                // (Its ports speak for it.)
                Some(Kind::World | Kind::Shield | Kind::Reactor | Kind::Armour | Kind::Crate) => {
                    false
                }
                None => lit > 0,
            };
            if now != was {
                changed.push((at, now));
            }
        }
        self.pending.extend(counting);
        let settling = self.settling;
        for (at, chip) in &mut self.chips {
            if !chip.circuit.busy() {
                continue;
            }
            chip.circuit.settling = settling;
            for (gate, now) in chip.circuit.step() {
                if let Some(port) = chip.exits.get(&gate) {
                    changed.push((Spot { port: *port, ..*at }, now));
                }
            }
            chip.circuit.settling = false;
            self.turned |= chip.circuit.take_turned();
        }
        // All at once, then their children answer at the next tick.
        for &(at, now) in &changed {
            self.turned |= self.kinds.get(&at) == Some(&Kind::Activator);
            if now {
                self.on.insert(at);
            } else {
                self.on.remove(&at);
            }
            if let Some(children) = self.children.get(&at) {
                self.pending.extend(children.iter().copied());
            }
        }
        // What was turned by hand is told too, last (it may have turned again since).
        for (at, _) in pressed {
            changed.retain(|(c, _)| *c != at);
            changed.push((at, self.on.contains(&at)));
        }
        changed
    }
}

impl Chip {
    /// What a port is told now; `None` when nothing is linked to it.
    fn told(&mut self, port: u8, now: Option<bool>) {
        let Some(gate) = self.gates.get(usize::from(port) - 1).copied() else {
            return;
        };
        let was = match now {
            Some(now) => self.circuit.outside.insert(gate, now),
            None => self.circuit.outside.remove(&gate),
        };
        if was != now {
            self.circuit.pending.insert(gate);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(c: &mut Circuit, ticks: usize) {
        for _ in 0..ticks {
            c.step();
        }
    }

    fn gate(kind: Kind, a: bool, b: bool) -> bool {
        let (x, y, g) = ([0, 0, 0], [1, 0, 0], [2, 0, 0]);
        let mut c = Circuit::new(
            [
                (x, Kind::Activator.paint()),
                (y, Kind::Activator.paint()),
                (g, kind.paint()),
            ],
            [(x, g), (y, g)],
            [],
        );
        if a {
            c.press(x);
        }
        if b {
            c.press(y);
        }
        run(&mut c, 4);
        c.is_on(g)
    }

    #[test]
    fn the_gates_say_what_their_names_say() {
        for (a, b) in [(false, false), (true, false), (false, true), (true, true)] {
            assert_eq!(gate(Kind::And, a, b), a && b, "and {a} {b}");
            assert_eq!(gate(Kind::Or, a, b), a || b, "or {a} {b}");
            assert_eq!(gate(Kind::Xor, a, b), a ^ b, "xor {a} {b}");
            assert_eq!(gate(Kind::Not, a, b), !(a || b), "not {a} {b}");
        }
    }

    #[test]
    fn only_links_that_mean_something_are_offered() {
        let (gate, switch) = (Kind::And.paint(), Kind::Activator.paint());
        assert!(may_link(switch, gate) && may_link(gate, look(gate, true)));
        assert!(may_link(
            Kind::Range.paint(),
            Kind::Thruster.facing([0, 0, 1])
        ));
        assert!(
            may_link(gate, Kind::SeekRock.paint()),
            "a sensor is told when to look"
        );
        assert!(!may_link(gate, 1) && !may_link(1, gate) && !may_link(gate, 0));
        for mute in [
            Kind::Pull,
            Kind::Thruster,
            Kind::Unload,
            Kind::Beacon,
            Kind::Shutter,
        ] {
            assert!(!may_link(mute.paint(), gate), "{mute:?}");
            assert!(may_link(gate, mute.paint()), "{mute:?}");
        }
    }

    #[test]
    fn a_signal_goes_down_a_chain_a_step_a_tick() {
        let cells: Vec<Cell> = (0..5).map(|i| [i, 0, 0]).collect();
        let mut voxels = vec![(cells[0], Kind::Activator.paint())];
        voxels.extend(cells[1..].iter().map(|c| (*c, Kind::Or.paint())));
        let links: Vec<_> = cells.windows(2).map(|w| (w[0], w[1])).collect();
        let mut c = Circuit::new(voxels, links, []);
        run(&mut c, 3);
        assert!(!c.busy());
        c.press(cells[0]);
        for (i, at) in cells.iter().enumerate().skip(1) {
            assert!(!c.is_on(*at));
            c.step();
            assert!(c.is_on(*at), "{i}");
        }
        // A plain voxel as a child shows its parent: a door, a lamp.
        let lamp = [9, 0, 0];
        assert_eq!(c.link(cells[4], lamp), Some(true));
        c.step();
        assert!(c.is_on(lamp));
        // Taken off, the gate takes its links with it.
        c.set(cells[4], 0);
        c.step();
        assert!(!c.is_on(lamp));
        assert!(
            c.links()
                .iter()
                .all(|(a, b)| *a != cells[4] && *b != cells[4])
        );
    }

    #[test]
    fn a_pulse_beats_and_an_activator_counts_its_beats() {
        let (pulse, switch) = ([0, 0, 0], [0, 1, 0]);
        let mut c = Circuit::new(
            [
                (pulse, Kind::Pulse.paint()),
                (switch, Kind::Activator.paint()),
            ],
            [(pulse, switch)],
            [],
        );
        let mut flashes = 0;
        let mut turns = 0;
        let mut was = false;
        for _ in 0..(BEAT * 6) {
            for (at, on) in c.step() {
                if at == pulse && on {
                    flashes += 1;
                }
                if at == switch {
                    assert_ne!(on, was);
                    was = on;
                    turns += 1;
                }
            }
        }
        assert_eq!(flashes, 6);
        assert_eq!(turns, 6, "each beat turns the switch once");
        // A NOT fed back to itself just beats, and does not lock up.
        let mut c = Circuit::new(
            [([0, 0, 0], Kind::Not.paint())],
            [([0, 0, 0], [0, 0, 0])],
            [],
        );
        assert!(c.links().is_empty(), "no link to itself");
        let (a, b) = ([0, 0, 0], [1, 0, 0]);
        c.set(b, Kind::Not.paint());
        c.link(a, b);
        c.link(b, a);
        let states: Vec<bool> = (0..8)
            .map(|_| {
                c.step();
                c.is_on(a)
            })
            .collect();
        assert!(
            states.contains(&true) && states.contains(&false),
            "{states:?}"
        );
    }

    #[test]
    fn a_delay_waits_and_a_sensor_looks_when_asked() {
        let (switch, delay, sensor) = ([0, 0, 0], [1, 0, 0], [2, 0, 0]);
        let mut c = Circuit::new(
            [
                (switch, Kind::Activator.paint()),
                (delay, Kind::Delay.paint()),
                (sensor, Kind::Full.paint()),
            ],
            [(switch, delay), (switch, sensor)],
            [],
        );
        c.sense(sensor, true);
        run(&mut c, 3);
        assert!(!c.is_on(sensor) && c.sensors().count() == 0, "not asked");
        c.press(switch);
        run(&mut c, 1);
        assert!(c.is_on(sensor) && c.sensors().count() == 1);
        run(&mut c, DELAY as usize - 1);
        assert!(!c.is_on(delay));
        run(&mut c, 1);
        assert!(c.is_on(delay) && !c.busy());
        c.sense(sensor, false);
        c.press(switch);
        run(&mut c, 1);
        assert!(!c.is_on(delay) && !c.is_on(sensor));
    }

    #[test]
    fn paints_and_links_have_their_limits() {
        // Those already kept in saves stay what they were.
        assert_eq!(Kind::Activator.paint(), 55);
        assert_eq!(Kind::Pull.paint(), 65);
        assert_eq!(Kind::Push.paint(), 71);
        for kind in KINDS {
            assert_eq!(Kind::of(kind.paint()), Some(kind));
            assert_eq!(Kind::of(look(kind.paint(), true)), Some(kind));
            assert_eq!(unlit(look(kind.paint(), true)), kind.paint());
        }
        assert_eq!(Kind::of(FIRST - 1), None);
        assert_eq!(Kind::of(LAST + 1), None);
        // Every paint is a kind's, on or off, and only a laser's look somewhere.
        for paint in FIRST..=LAST {
            let kind = Kind::of(paint).unwrap();
            assert_eq!(look(unlit(paint), is_lit(paint)), paint);
            let looks = way_of(kind.paint()).is_some();
            assert_eq!(way_of(paint).is_some(), looks);
            for way in WAYS {
                let there = turned(paint, way);
                assert_eq!(Kind::of(there), Some(kind));
                assert_eq!(is_lit(there), is_lit(paint));
                assert_eq!(way_of(there), looks.then_some(way));
            }
        }
        assert_eq!(turned(7, WAYS[0]), 7);
        let mut c = Circuit::new([([0, 0, 0], Kind::Or.paint())], [], []);
        assert_eq!(c.link([5, 5, 5], [0, 0, 0]), None, "from no gate");
        assert_eq!(c.link([0, 0, 0], [LINK_REACH + 1, 0, 0]), None);
        assert_eq!(c.link([0, 0, 0], [1, 0, 0]), Some(true));
        assert_eq!(
            c.link([0, 0, 0], [1, 0, 0]),
            Some(false),
            "a second time unlinks"
        );
        // Activators keep their state, the rest is worked out again.
        c.set([3, 0, 0], Kind::Activator.paint());
        c.press([3, 0, 0]);
        let kept = Circuit::read(
            [([3, 0, 0], Kind::Activator.paint())],
            &Divided::default(),
            &c.links(),
            &c.latched(),
        );
        assert!(kept.is_on([3, 0, 0]));
    }

    #[test]
    fn small_gates_side_by_side_work_as_large_ones() {
        let small = |x: u16| Small {
            grain: 2,
            at: [x, 0, 0],
        };
        let cell = [1, 2, 3];
        let at = |x: u16| Spot::new(cell, small(x));
        let mut divided = Divided::default();
        for (x, kind) in [Kind::Activator, Kind::Not, Kind::Not].iter().enumerate() {
            divided.set(cell, small(x as u16), kind.paint(), 0);
        }
        let links = [(at(0), at(1)), (at(1), at(2)), (at(2), Spot::from([0; 3]))];
        // As they are told and kept.
        let text = serde_json::to_string(&links).unwrap();
        assert!(text.ends_with("[1,2,3,2,2,0,0],[0,0,0]]]"), "{text}");
        let links: Vec<(Spot, Spot)> = serde_json::from_str(&text).unwrap();
        for wrong in [
            "[1,2]",
            "[1,2,3,2,4,0,0]",
            "[1,2,3,9,0,0,0]",
            "[1,2,3,2,-1,0,0]",
        ] {
            assert!(serde_json::from_str::<Spot>(wrong).is_err(), "{wrong}");
        }
        let door = ([0; 3], 7);
        let mut c = Circuit::read([door], &divided, &links, &[at(0)]);
        run(&mut c, 4);
        assert!(!c.is_on(at(1)) && c.is_on(at(2)) && c.is_on([0; 3]));
        assert!(c.press(at(0)));
        run(&mut c, 4);
        assert!(c.is_on(at(1)) && !c.is_on(at(2)));
        // Eight alike stay eight; a whole voxel over them takes them and their links away.
        assert_eq!(divided.gates().count(), 3);
        c.set(cell, 7);
        assert!(c.links().is_empty() && c.kind(at(1)).is_none());
    }
}
