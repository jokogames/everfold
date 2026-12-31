//! What the client and the server say to each other, and the procedural generation both sides
//! agree on.
//!
//! The wire format of v0.1 is one JSON object per line over TCP: easy to read in a log, easy to
//! change while the game takes shape. It will move to a binary encoding once the messages settle.

pub mod afar;
pub mod andromeda;
pub mod arms;
pub mod balance;
pub mod beyond;
pub mod caves;
pub mod city;
pub mod computer;
pub mod deck;
pub mod dig;
pub mod drive;
pub mod drone;
pub mod exotic;
pub mod flora;
pub mod fronts;
pub mod galaxies;
pub mod gas;
pub mod gear;
pub mod givers;
pub mod known;
pub mod laser;
pub mod logic;
pub mod market;
pub mod milkyway;
pub mod minerals;
pub mod modes;
pub mod moons;
pub mod nav;
pub mod nebulae;
pub mod orbit;
pub mod packed;
pub mod perils;
pub mod platform;
pub mod powers;
pub mod procgen;
pub mod quests;
pub mod reach;
pub mod research;
pub mod ruins;
pub mod rules;
pub mod shipyard;
pub mod sights;
pub mod small;
pub mod sol;
pub mod stars;
pub mod starter;
pub mod terrain;
pub mod town;
pub mod universe;
pub mod world;

use serde::{Deserialize, Serialize};

/// Bumped whenever a message changes shape; a client and a server of different versions refuse
/// each other at the handshake.
pub const PROTOCOL_VERSION: u32 = 40;

/// The port a galaxy server listens on by default.
pub const DEFAULT_PORT: u16 = 7777;

pub const MIN_NAME_CHARS: usize = 3;
pub const MAX_NAME_CHARS: usize = 24;

/// A name a player may carry: letters, digits, `-` and `_`, within the length bounds.
pub fn is_valid_name(name: &str) -> bool {
    let count = name.chars().count();
    (MIN_NAME_CHARS..=MAX_NAME_CHARS).contains(&count)
        && name
            .chars()
            .all(|c| c.is_alphanumeric() || c == '-' || c == '_')
}

pub use modes::{Mode, OBSERVER, SPECIAL, TESTING, Tester, tester};
use orbit::{Elements, G, State, V3};

/// A rotation as a quaternion `[x, y, z, w]`.
pub type Quat = [f32; 4];

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(tag = "type")]
pub enum ClientMessage {
    /// The first message of every connection. A bot says it is one (it is shown as one); it plays
    /// by the same rules as anyone.
    Hello {
        protocol: u32,
        name: String,
        #[serde(default)]
        bot: bool,
    },
    /// From a lift of the giant station, to where another stops (answered by
    /// [`ServerMessage::Lifted`]).
    Lift {
        to: city::Stop,
    },
    /// Where the player stands aboard the station, ten times a second while they move (it is how
    /// the others see them walk).
    Moved {
        place: Place,
    },
    /// A quest of the journal done, by its id.
    QuestDone {
        quest: String,
    },
    /// A voxel of the station or of a ship changed, in build mode.
    Edit {
        edit: VoxelEdit,
    },
    /// The same, of a voxel smaller than a cell ([`small`]).
    Carve {
        edit: small::SmallEdit,
    },
    /// A new ship started in build mode: its piloting post (its core), placed there; or with
    /// `drone`, a whole mining drone ([`drone::miner`]), turned off.
    NewShip {
        place: ShipPlace,
        #[serde(default)]
        drone: bool,
    },
    /// A drone that fights, whole ([`drone::sentry`]), turned off: where one builds ships, or
    /// afloat by a ship of one's own.
    Sentry {
        place: ShipPlace,
    },
    /// A ship of the player's made again, in blocks they can change, over the one there: the one
    /// they were given with its weapons ([`arms::fitted`]), or one they built.
    CopyShip {
        ship: u64,
    },
    /// The player's own ship drawn otherwise, before its first flight and from beside it
    /// (answered to everyone by [`ServerMessage::Redrawn`]).
    Redraw {
        design: shipyard::Design,
    },
    /// Far from their own ship, on foot, the player has it made anew where they are: there on the
    /// ground, or on a pad when they are at the station. What was in its hold is lost. It can be
    /// drawn otherwise until it flies ([`ServerMessage::Redrawn`]).
    Rebuild {
        design: shipyard::Design,
    },
    /// Taking the controls of a ship (`Some`), or leaving them (`None`). The server answers
    /// everyone with [`ServerMessage::Piloted`]: only then is the player at the controls.
    Pilot {
        ship: Option<u64>,
    },
    /// Where the ship the player pilots is now, several times a second while it moves.
    ShipMoved {
        ship: u64,
        place: ShipPlace,
    },
    /// The laser of the ship the player pilots is on the asteroid: told every
    /// [`rules::MINING_TICK`] while it is. The server fills the hold if the ship is in range.
    Mine {
        ship: u64,
    },
    /// The hold of the ship the player pilots emptied into their account: only in the hangar.
    Unload {
        ship: u64,
    },
    /// Ultra-boost: the ship the player pilots warps to a beacon of its system. Only out of the
    /// spaceport, at speed; everyone is told with [`ServerMessage::ShipWarped`].
    Warp {
        ship: u64,
        #[serde(with = "crate::universe::wire::beacon")]
        to: u32,
    },
    /// Through the portal the ship the player pilots is in: out of its twin
    /// ([`ServerMessage::ShipPlaced`]).
    Jump {
        ship: u64,
    },
    /// Between the stars, the ship the player pilots, from open space at speed, to the star's
    /// beacon `to` of another system ([`ServerMessage::ShipPlaced`]).
    Leap {
        ship: u64,
        #[serde(with = "crate::universe::wire::beacon")]
        to: u32,
    },
    /// Out of ultra-boost at once, wherever the ship the player pilots is on its way
    /// ([`ServerMessage::ShipPlaced`]); not in the air of a world.
    Stop {
        ship: u64,
    },
    /// Down to the ground of the planet or moon whose beacon the ship the player pilots is at, or
    /// up from it: flown as a warp is ([`ServerMessage::ShipWarped`]).
    /// `base`: beside which of that world's bases; none for the last one started there, if any.
    Land {
        ship: u64,
        #[serde(with = "crate::universe::wire::beacon")]
        body: u32,
        #[serde(default)]
        base: Option<u64>,
        /// Where on that world, when the pilot picked a place: the way from its centre, in its
        /// own turning frame (the nearest good ground there).
        #[serde(default)]
        spot: Option<[f32; 3]>,
    },
    /// The first voxel of a new base, set on the ground of a world near the player: its frame is
    /// that of the ground under it, `height` how far over that ground's blocks it stands (below zero in
    /// a hole dug there). Everyone is told with [`ServerMessage::ShipAdded`].
    Found {
        frame: nav::Frame,
        voxel: u8,
        height: f32,
    },
    Climb {
        ship: u64,
    },
    /// A place (a beacon) kept in the player's bookmarks, or no longer.
    Bookmark {
        #[serde(with = "crate::universe::wire::beacon")]
        beacon: u32,
        kept: bool,
    },
    /// Another player kept among one's friends, by their name, or no longer.
    Friend {
        name: String,
        kept: bool,
    },
    /// The players this galaxy knows whose name has that in it, whether they are there or not
    /// (answered by [`ServerMessage::Known`]).
    Find {
        text: String,
    },
    /// A link from a logic voxel to another voxel of the same grid (the station's, or a ship's
    /// or a base's), or taken away when it was there ([`logic`]).
    Link {
        #[serde(default)]
        ship: Option<u64>,
        from: logic::Spot,
        to: logic::Spot,
    },
    /// A box of a grid, between two cells, made a block one may set ([`world`]); answered by
    /// [`ServerMessage::Made`].
    MakeWorld {
        #[serde(default)]
        ship: Option<u64>,
        from: [i32; 3],
        to: [i32; 3],
        name: String,
    },
    /// The same with a whole galaxy, whatever its size.
    MakeGalaxy {
        galaxy: world::GalaxyIn,
    },
    /// Such a block set.
    PutWorld {
        #[serde(default)]
        ship: Option<u64>,
        at: logic::Spot,
        world: world::Id,
    },
    /// What a block holds (answered by [`ServerMessage::World`]).
    AskWorld {
        world: world::Id,
    },
    /// E on an activator.
    Press {
        #[serde(default)]
        ship: Option<u64>,
        at: logic::Spot,
    },
    /// E on a vein of ore in a cave ([`caves`]): the cave by its frame, the cell.
    Gather {
        cave: nav::Frame,
        at: [i32; 3],
    },
    /// Another way of playing asked for (answered by [`ServerMessage::Mode`]).
    Mode {
        mode: Mode,
    },
    /// The quests left aside, or taken up again.
    IgnoreQuests {
        ignored: bool,
    },
    /// Something asked at the market one is at ([`market`]): answered by
    /// [`ServerMessage::Market`], and by [`ServerMessage::Purse`] when something changed hands.
    Deal {
        deal: market::Deal,
    },
    /// The seed set in the ground of the world one stands on ([`quests::SEED`]): a tree grows
    /// there, `frame` that of the ground under it.
    Sow {
        frame: nav::Frame,
    },
    /// A stroke given to the ground of the world one stands on ([`dig`]).
    Dig {
        plot: dig::Plot,
        stroke: dig::Stroke,
    },
    /// What was dug of a tile of ground, asked on coming near it (answered by
    /// [`ServerMessage::Holes`]).
    Holes {
        tile: dig::Tile,
    },
    /// Told every [`perils::BREATH`] by who may be under the ground of a world, or whose suit is
    /// worn (answered by [`ServerMessage::Suit`]).
    Breathe,
    /// One of the player's tools bettered, for what [`gear::price`] says.
    Better {
        piece: gear::Piece,
    },
    /// All the weapons of a kind of the ship the player pilots shoot once ([`arms`]): `way` in the
    /// ship's frame of reference (its place's), and what missiles go after.
    Fire {
        ship: u64,
        arm: arms::Arm,
        way: [f32; 3],
        #[serde(default)]
        target: Option<u64>,
    },
    /// What the player's game saw of those shots meet a ship: how many, and where on it (metres,
    /// in its own frame).
    Hit {
        ship: u64,
        arm: arms::Arm,
        target: u64,
        at: [f32; 3],
        shots: u32,
    },
    /// The player fights for a side from now on, or for nobody ([`fronts`]).
    Enlist {
        side: Option<arms::Side>,
    },
}

/// A voxel of Everlasting Encounter changed: where (in voxels of its insides' grid, a quarter of a
/// metre each, from the station's origin), and what it is now (an index into the station's
/// paints, in the order the client lays them out; 0 is air).
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
pub struct VoxelEdit {
    pub at: [i32; 3],
    pub voxel: u8,
    /// The ship whose voxel it is (in the ship's own grid, its core at the origin); none for the
    /// station.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ship: Option<u64>,
}

/// Where a ship is: the centre of its core, in metres in its frame (the station's, or a beacon's:
/// see [`nav`]), and how it is turned there.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq)]
pub struct ShipPlace {
    pub position: [f32; 3],
    pub rotation: Quat,
    #[serde(default)]
    pub frame: nav::Frame,
}

impl ShipPlace {
    /// Numbers, not too far off, and a rotation that is one.
    pub fn is_sane(&self) -> bool {
        let numbers = self
            .position
            .iter()
            .chain(&self.rotation)
            .all(|v| v.is_finite());
        let length = self.rotation.iter().map(|v| v * v).sum::<f32>().sqrt();
        numbers
            && self.position.iter().all(|v| v.abs() <= MAX_SHIP_DISTANCE)
            && (length - 1.0).abs() < 0.01
    }
}

/// How far from the station's origin a ship may fly, in metres, for now (the station's frame is
/// kept in single precision: centimetres out there).
pub const MAX_SHIP_DISTANCE: f32 = 100_000.0;

/// How far from its core a ship's voxels may be, in voxels (a quarter of a metre: 64 m).
pub const MAX_SHIP_REACH: i32 = 256;

/// The same for a base's, from its first voxel (250 m).
pub const MAX_BASE_REACH: i32 = 1_000;

/// How far from its frame's origin the middle of a base's first voxel is, straight up: half a
/// voxel, so that it stands on the ground.
pub const BASE_FOOT: f32 = 0.125;

/// A ship: voxels in a grid of their own around its core (its piloting post, always at the
/// origin and not among `voxels`), which anyone can fly (one at a time) and build on.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Ship {
    pub id: u64,
    pub name: String,
    /// Who started it.
    pub owner: String,
    pub place: ShipPlace,
    /// Its voxels, the core aside: where, and what (an index into the station's paints).
    #[serde(with = "packed")]
    pub voxels: Vec<([i32; 3], u8)>,
    /// Its cells that are divided ([`small`]).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub small: small::Packed,
    /// Who is at its controls now.
    #[serde(default)]
    pub pilot: Option<String>,
    /// The ship its owner was given: its voxels are its `design`'s (and `voxels` is empty); it
    /// cannot be built on.
    #[serde(default)]
    pub starter: bool,
    /// What a given ship is drawn from; none for the first shuttles, all alike
    /// ([`starter::starter_ship`]).
    #[serde(default)]
    pub design: Option<shipyard::Design>,
    /// A given ship that has not flown yet: its owner may still have another drawn.
    #[serde(default)]
    pub fresh: bool,
    /// The pad it waits on, while its owner is aboard.
    #[serde(default)]
    pub home: Option<[f32; 3]>,
    /// Ore in its hold.
    #[serde(default)]
    pub hold: u32,
    /// Built on the ground of a world: it has no core (all its voxels are among `voxels`), nobody
    /// flies it, and it is gone once its last voxel is taken off.
    #[serde(default)]
    pub base: bool,
    /// Its logic's links, parent to child, and what of it is on.
    #[serde(default)]
    pub links: Vec<(logic::Spot, logic::Spot)>,
    #[serde(default)]
    pub lit: Vec<logic::Spot>,
    /// Its blocks that hold a world, and which.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub blocks: Vec<(logic::Spot, world::Id)>,
    /// Its voxels torn off in a fight: still of its plan, and there again once it is mended.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub torn: Vec<[i32; 3]>,
    /// A ship of the war, flown by nobody: its side.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub side: Option<arms::Side>,
    /// Special's platform: a base whose voxels are [`platform::plan`]'s; `voxels` has only what
    /// was changed since (0 where one was taken off).
    #[serde(default)]
    pub platform: bool,
}

/// Where a player stands: metres in the station's own frame (its deck at y = 0, its up along +y) or
/// in that of the ground they landed on, and which way they face (radians about its up).
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq)]
pub struct Place {
    pub position: [f32; 3],
    pub heading: f32,
    #[serde(default)]
    pub frame: nav::Frame,
    /// Out of their ship in space, floating in their suit: how their body lies. The position is
    /// then that of its middle, not of its feet.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub drift: Option<Quat>,
}

impl Place {
    /// Numbers, not too far off, and a body that lies some way.
    pub fn is_sane(&self) -> bool {
        let far = match self.drift {
            Some(_) => MAX_SHIP_DISTANCE,
            None => rules::STATION_REACH,
        };
        self.position
            .iter()
            .chain(std::iter::once(&self.heading))
            .all(|v| v.is_finite() && v.abs() < far)
            && self.drift.is_none_or(|turn| {
                (turn.iter().map(|v| v * v).sum::<f32>().sqrt() - 1.0).abs() < 0.01
            })
    }
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(tag = "type")]
pub enum ServerMessage {
    /// A block that holds a world set, its voxel with it.
    WorldPut {
        #[serde(default)]
        ship: Option<u64>,
        at: logic::Spot,
        world: world::Id,
    },
    /// What a block holds.
    World { world: Box<world::World> },
    /// A world just made, for who asked.
    Made { world: Box<world::World> },
    /// The handshake succeeded: who the player is, and where they are.
    Welcome(Box<Welcome>),
    /// The handshake failed; the server closes the connection after it.
    Rejected { reason: String },
    /// Someone else changed a voxel of the station or of a ship.
    Edited { edit: VoxelEdit },
    /// The same, of a voxel smaller than a cell.
    Carved { edit: small::SmallEdit },
    /// Someone else is aboard: told for everyone already there just after the welcome, then for
    /// each who arrives. `presence` stands for this connection of theirs (one person may be
    /// connected twice); `place` is none on a first arrival (the station's arrival point).
    Joined {
        presence: u64,
        name: String,
        place: Option<Place>,
        #[serde(default)]
        bot: bool,
    },
    /// Someone else moved.
    Walked { presence: u64, place: Place },
    /// A lift took the player there (sent to them alone; the others see them walk).
    Lifted { place: Place },
    /// Someone else left.
    Left { presence: u64 },
    /// A ship was started (sent to everyone, its builder too).
    ShipAdded { ship: Box<Ship> },
    /// A player's own ship drawn otherwise, or made anew somewhere else (sent to everyone): the
    /// ship as it is now.
    Redrawn { ship: Box<Ship> },
    /// A ship was taken apart to its core, and its core taken off.
    ShipRemoved { ship: u64 },
    /// Someone else's ship moved.
    ShipMoved { ship: u64, place: ShipPlace },
    /// Who is at a ship's controls now (sent to everyone).
    Piloted { ship: u64, pilot: Option<String> },
    /// What a ship's hold has now, and whether its laser is on the asteroid (sent to everyone).
    Hold { ship: u64, ore: u32, mining: bool },
    /// The ore the player has brought back, all told (sent to them alone).
    Account { ore: u64 },
    /// A ship nobody pilots emptied its hold in the hangar, for its owner (sent to everyone): what
    /// they have brought back now, all told.
    Delivered { owner: String, ore: u64 },
    /// A ship went into ultra-boost (sent to everyone, its pilot too): where it is at any time
    /// until it arrives follows from the warp.
    ShipWarped { ship: u64, warp: nav::Warp },
    /// A ship was put somewhere by the server, out of a portal or stopped in ultra-boost (sent to everyone, its pilot too).
    ShipPlaced { ship: u64, place: ShipPlace },
    /// A link of a grid's logic made or taken away (sent to everyone).
    Linked {
        #[serde(default)]
        ship: Option<u64>,
        from: logic::Spot,
        to: logic::Spot,
        made: bool,
    },
    /// Voxels of a grid's logic that turned on or off (sent to everyone).
    Signals {
        #[serde(default)]
        ship: Option<u64>,
        #[serde(default)]
        on: Vec<logic::Spot>,
        #[serde(default)]
        off: Vec<logic::Spot>,
    },
    /// A cell of ore taken out of a cave (sent to everyone): by whom, and what it was.
    Gathered {
        cave: nav::Frame,
        at: [i32; 3],
        by: String,
        ore: caves::Ore,
    },
    /// How the player plays from now on (sent to them alone).
    Mode { mode: Mode },
    /// What they have now (sent to them alone).
    Purse { purse: market::Purse },
    /// A quest done, or a mark toward one kept, and the photons it paid (sent to them alone).
    Done { quest: String, paid: u64 },
    /// What is offered at the auctions, and whether what was asked was done (sent to who asked).
    Market { lots: Vec<market::Lot>, done: bool },
    /// Who has that in their name, of all those who ever came (sent to who asked).
    Known { text: String, found: Vec<Known> },
    /// Another player took this one among their friends (sent to them alone).
    Befriended { by: String },
    /// Someone took a player's lot (sent to everyone): what its seller has now.
    Sold {
        lot: market::Lot,
        purse: market::Purse,
    },
    /// A stroke given to the ground (sent to everyone, who gave it too).
    Dug {
        plot: dig::Plot,
        stroke: dig::Stroke,
        /// Whose, by their presence; 0 for rock that fell.
        by: u64,
    },
    /// What the player's last stroke brought them (sent to them alone).
    Haul { got: Vec<(market::Good, u64)> },
    /// All that was dug of a tile of ground: instead of what one knew of it.
    Holes {
        tile: dig::Tile,
        plots: Vec<(dig::Plot, Vec<dig::Stroke>)>,
    },
    /// What is left of the player's suit, 0 to 1, what wears it, and what just hit it (sent to them
    /// alone, as all that is under the ground).
    Suit {
        left: f32,
        by: Option<perils::Peril>,
        hit: Option<perils::Peril>,
    },
    /// A pocket of gas opened, in a plot's frame: how wide it is.
    Burst {
        plot: dig::Plot,
        at: [f32; 3],
        wide: f32,
    },
    /// Rock cracks overhead: it falls in [`perils::CRACKS`].
    Cracks { plot: dig::Plot, at: [f32; 3] },
    /// Their suit gone, the player was brought back up there.
    Fainted { place: Place },
    /// What the player digs with now (sent to them alone).
    Gear { gear: gear::Gear },
    /// All they left at the bottom of the worlds.
    Caches { caches: Vec<perils::Cache> },
    /// A ship shoots, so many weapons of a kind at once (sent to everyone, who shoots too):
    /// which way in its frame, and at whom, when it is known.
    Shot {
        ship: u64,
        arm: arms::Arm,
        shots: u32,
        way: [f32; 3],
        #[serde(default)]
        target: Option<u64>,
    },
    /// A ship was hit (sent to everyone): by whom, where on it (metres, in its own frame), how it
    /// is now, and what was torn off.
    Struck {
        ship: u64,
        by: Option<u64>,
        arm: arms::Arm,
        at: [f32; 3],
        vitals: arms::Vitals,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        torn: Vec<[i32; 3]>,
    },
    /// How a ship that was in a fight is now (sent to everyone).
    Vitals { ship: u64, vitals: arms::Vitals },
    /// A ship is destroyed (sent to everyone): where, and by whom (a player's name, or a side's).
    /// Its pilot has it again in so many seconds; none, it is gone for good.
    Wrecked {
        ship: u64,
        by: Option<String>,
        place: ShipPlace,
        back: Option<f64>,
    },
    /// What floats by a wreck, for whoever flies by.
    Wreck { wreck: Wreck },
    /// Taken, by a ship; or nobody came.
    WreckGone { wreck: u64, by: Option<u64> },
    /// How the fronts are (sent to everyone, when they move), and which of them just changed hands.
    Fronts {
        lines: Vec<fronts::Line>,
        #[serde(default)]
        taken: Option<u8>,
    },
    /// Whom the player fights for and what they are worth there; and, for a ship just shot down, the
    /// photons it paid (sent to them alone).
    Service {
        service: Service,
        #[serde(default)]
        paid: Option<u64>,
    },
    /// Reserved for linking galaxies: the player leaves this server for another one, which knows
    /// them by `ticket`. Not sent yet (see docs/galaxies.md).
    Transfer {
        address: String,
        galaxy_id: String,
        ticket: String,
    },
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Welcome {
    pub player_id: u64,
    pub galaxy: GalaxyInfo,
    /// The star system the player is in: the solar system, for everyone, for now.
    pub system: StarSystem,
    /// The universe clock, in seconds: planets are where their orbits put them at this time.
    pub universe_time: f64,
    /// Where the player last stood aboard Everlasting Encounter; none on their first arrival (they start at the
    /// station's arrival point).
    pub place: Option<Place>,
    /// The quests the player has already done.
    pub quests_done: Vec<String>,
    /// How many people have come aboard so far.
    pub players: u64,
    /// Every change made to the station's voxels so far, in order.
    #[serde(default)]
    pub station_edits: Vec<VoxelEdit>,
    /// The station's cells that are divided ([`small`]), [`small::KEPT`] where it is as it was built.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub station_small: small::Packed,
    /// How finely one may build here: how many times a cell may be halved.
    #[serde(default)]
    pub grain: u8,
    /// How fine the ground of the worlds is here ([`terrain::set_fine`]).
    #[serde(default)]
    pub ground: u8,
    /// The ground that stays as it was before it went finer, built on already.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub settled: Vec<terrain::Settled>,
    /// The ships built so far.
    #[serde(default)]
    pub ships: Vec<Ship>,
    /// The ore the player has brought back, all told.
    #[serde(default)]
    pub ore: u64,
    /// The places they keep in their bookmarks, by their beacons.
    #[serde(default, with = "universe::wire::beacons")]
    pub bookmarks: Vec<u32>,
    /// The station's logic: its links, parent to child, and what of it is on.
    #[serde(default)]
    pub station_links: Vec<(logic::Spot, logic::Spot)>,
    #[serde(default)]
    pub station_lit: Vec<logic::Spot>,
    /// Its blocks that hold a world, and which.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub station_blocks: Vec<(logic::Spot, world::Id)>,
    /// The worlds they made, and their names.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub worlds: Vec<(world::Id, String)>,
    /// The ore taken out of the caves so far: each cave by its frame, and its cells.
    #[serde(default)]
    pub gathered: Vec<(nav::Frame, Vec<[i32; 3]>)>,
    /// How they play.
    #[serde(default)]
    pub mode: Mode,
    /// Their photons and minerals (their ore is there too).
    #[serde(default)]
    pub purse: market::Purse,
    /// Whether they left the quests aside.
    #[serde(default)]
    pub quests_ignored: bool,
    /// The players they keep as friends, by their names.
    #[serde(default)]
    pub friends: Vec<String>,
    /// Whether the autopilot may take one to another player here.
    #[serde(default)]
    pub joins: bool,
    /// What they left at the bottom of the worlds, to be fetched.
    #[serde(default)]
    pub caches: Vec<perils::Cache>,
    /// What they dig with.
    #[serde(default)]
    pub gear: gear::Gear,
    /// The war: its fronts, what floats by the wrecks, and whom they fight for.
    #[serde(default)]
    pub fronts: Vec<fronts::Line>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub wrecks: Vec<Wreck>,
    #[serde(default)]
    pub service: Service,
}

/// What a destroyed ship leaves.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq)]
pub struct Wreck {
    pub id: u64,
    pub frame: nav::Frame,
    pub at: [f32; 3],
    pub ore: u32,
}

/// Whom a player fights for, and what they have earned there.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Service {
    #[serde(default)]
    pub side: Option<arms::Side>,
    #[serde(default)]
    pub merit: u32,
}

/// Someone who came to this galaxy, there now or not.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct Known {
    pub name: String,
    #[serde(default)]
    pub bot: bool,
}

/// How many friends one keeps, and how many are found by a search, at most.
pub const MAX_FRIENDS: usize = 200;
pub const MAX_FOUND: usize = 30;

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct GalaxyInfo {
    /// Stable across restarts: what other galaxies will use to address this one.
    pub id: String,
    pub name: String,
    pub seed: u64,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct StarSystem {
    pub index: u64,
    pub name: String,
    /// Where the system lies in its galaxy, in light years from the galactic center.
    pub galactic_position: [f64; 3],
    pub star: Star,
    pub planets: Vec<Planet>,
    /// The other stars there, going round the first.
    #[serde(default)]
    pub companions: Vec<Companion>,
    /// What surrounds it, light years wide.
    #[serde(default)]
    pub cloud: Option<Cloud>,
    #[serde(default)]
    pub source: Source,
}

/// Where what is known of a system comes from.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Source {
    /// Real data: its star, and its planets if it has any.
    #[default]
    Real,
    /// A real star; its planets are generated, nobody having found any.
    RealStar,
    /// Generated.
    Made,
}

/// What a star is, or is no longer.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Default)]
pub enum StarKind {
    /// It shines by itself: on the main sequence, or a giant.
    #[default]
    Shining,
    WhiteDwarf,
    /// A neutron star whose beams sweep round, in so many seconds.
    Pulsar {
        period: f64,
    },
    /// `feeding`: a disc of matter falling into it, white hot. Its radius is its horizon's.
    BlackHole {
        feeding: bool,
    },
    /// Under way: its shell flying out since that time of the universe's clock.
    Supernova {
        since: f64,
    },
}

/// Another star of a system, going round the first.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Companion {
    pub name: String,
    pub star: Star,
    pub orbit: Orbit,
    /// Generated, though its star may be real.
    #[serde(default)]
    pub made: bool,
}

/// What a dead star left round it.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq)]
pub struct Cloud {
    pub kind: CloudKind,
    /// Metres.
    pub radius: f64,
    /// Linear RGB.
    pub color: [f32; 3],
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
pub enum CloudKind {
    /// A supernova's shell, torn in filaments.
    Remnant,
    /// Lit from within by its pulsar.
    Pulsar,
    /// The layers a dying star breathed out, round its white dwarf.
    Planetary,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Star {
    /// Metres.
    pub radius: f64,
    /// Kilograms.
    pub mass: f64,
    /// Linear RGB.
    pub color: [f32; 3],
    #[serde(default)]
    pub kind: StarKind,
}

impl Star {
    /// How far out its glowing matter reaches at a time: a supernova's shell, else itself.
    pub fn extent(&self, time: f64) -> f64 {
        match self.kind {
            StarKind::Supernova { since } => {
                self.radius + (time - since).max(0.0) * exotic::EJECTA_SPEED
            }
            _ => self.radius,
        }
    }

    /// How far from it ships come out to look at it.
    pub fn stand_off(&self, time: f64) -> f64 {
        match self.kind {
            StarKind::Shining | StarKind::WhiteDwarf => self.radius * 12.0,
            StarKind::Pulsar { .. } => 6.0e5,
            StarKind::BlackHole { .. } => self.radius * 24.0,
            StarKind::Supernova { .. } => self.extent(time) * 3.2,
        }
    }
    /// The gravitational parameter, G times the mass.
    pub fn mu(&self) -> f64 {
        G * self.mass
    }
}

/// Orbital elements as they travel: see [`orbit::Elements`].
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq)]
pub struct Orbit {
    pub a: f64,
    pub eccentricity: f64,
    pub inclination: f64,
    pub node: f64,
    pub periapsis: f64,
    /// True anomaly at universe time zero.
    pub anomaly: f64,
}

impl Orbit {
    pub fn elements(&self) -> Elements {
        Elements {
            a: self.a,
            eccentricity: self.eccentricity,
            inclination: self.inclination,
            node: self.node,
            periapsis: self.periapsis,
            anomaly: self.anomaly,
        }
    }
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Planet {
    pub name: String,
    pub kind: PlanetKind,
    /// Metres.
    pub radius: f64,
    /// Kilograms.
    pub mass: f64,
    /// Its orbit around the star.
    pub orbit: Orbit,
    /// How long it takes to turn once on itself, seconds.
    pub day: f64,
    /// Linear RGB.
    pub color: [f32; 3],
    pub has_ring: bool,
    /// What its ground is shaped from (see [`terrain`]).
    pub seed: u64,
}

impl Planet {
    pub fn mu(&self) -> f64 {
        G * self.mass
    }
}

impl Ship {
    /// The voxels it is drawn with: its design's when it was given, else its own.
    pub fn shape(&self) -> std::borrow::Cow<'_, [([i32; 3], u8)]> {
        if self.starter {
            shipyard::given(self.design).into()
        } else {
            (&self.voxels[..]).into()
        }
    }
}

impl StarSystem {
    /// Where companion `index` is around the star at universe time `time`.
    pub fn companion_state(&self, index: usize, time: f64) -> State {
        let c = &self.companions[index];
        let mu = self.star.mu() + c.star.mu();
        orbit::propagate(&c.orbit.elements().state(mu), mu, time)
    }

    /// Where planet `index` is around the star at universe time `time`.
    pub fn planet_state(&self, index: usize, time: f64) -> State {
        let mu = self.star.mu();
        let start = self.planets[index].orbit.elements().state(mu);
        orbit::propagate(&start, mu, time)
    }

    /// How far around planet `index` its own gravity rules rather than the star's.
    pub fn sphere_of_influence(&self, index: usize) -> f64 {
        let planet = &self.planets[index];
        orbit::sphere_of_influence(planet.orbit.a, planet.mass, self.star.mass)
    }

    /// The body whose gravity rules at `position` (around the star) at `time`: a planet by index
    /// when inside its sphere of influence, the star (`None`) otherwise.
    pub fn dominant(&self, position: V3, time: f64) -> Option<usize> {
        (0..self.planets.len()).find(|&i| {
            let planet = self.planet_state(i, time).position;
            orbit::length(orbit::sub(position, planet)) < self.sphere_of_influence(i)
        })
    }

    /// Where something on a free orbit, at `state` around the star at `from`, is at `to`: carried
    /// along its orbit around whichever body rules where it was (patched conics, one patch).
    pub fn coast(&self, state: &State, from: f64, to: f64) -> State {
        match self.dominant(state.position, from) {
            None => orbit::propagate(state, self.star.mu(), to - from),
            Some(i) => {
                let planet_then = self.planet_state(i, from);
                let relative = State {
                    position: orbit::sub(state.position, planet_then.position),
                    velocity: orbit::sub(state.velocity, planet_then.velocity),
                };
                let moved = orbit::propagate(&relative, self.planets[i].mu(), to - from);
                let planet_now = self.planet_state(i, to);
                State {
                    position: orbit::add(moved.position, planet_now.position),
                    velocity: orbit::add(moved.velocity, planet_now.velocity),
                }
            }
        }
    }
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlanetKind {
    Molten,
    Rocky,
    /// A world with seas and life: the Earth, and others like it.
    Viable,
    Ice,
    GasGiant,
}

impl PlanetKind {
    pub fn label(self) -> &'static str {
        match self {
            PlanetKind::Molten => "molten",
            PlanetKind::Rocky => "rocky",
            PlanetKind::Viable => "living",
            PlanetKind::Ice => "ice",
            PlanetKind::GasGiant => "gas giant",
        }
    }
}

/// One message as a line of the wire format.
pub fn encode<T: Serialize>(message: &T) -> String {
    let mut line = serde_json::to_string(message).expect("messages always serialize");
    line.push('\n');
    line
}

pub fn decode<'a, T: Deserialize<'a>>(line: &'a str) -> Result<T, serde_json::Error> {
    serde_json::from_str(line.trim_end())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        assert!(is_valid_name("Probe-7_Kestrel"));
        assert!(!is_valid_name("ab"));
        assert!(!is_valid_name("has space"));
        assert!(!is_valid_name(&"x".repeat(MAX_NAME_CHARS + 1)));
    }

    #[test]
    fn round_trip() {
        let message = ClientMessage::Hello {
            protocol: PROTOCOL_VERSION,
            name: "Probe".into(),
            bot: false,
        };
        let line = encode(&message);
        assert!(line.ends_with('\n'));
        assert_eq!(decode::<ClientMessage>(&line).unwrap(), message);
    }

    #[test]
    fn presence_round_trip() {
        let message = ServerMessage::Joined {
            presence: 3,
            name: "Vega".into(),
            place: None,
            bot: true,
        };
        assert_eq!(decode::<ServerMessage>(&encode(&message)).unwrap(), message);
    }
}
