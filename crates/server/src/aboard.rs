//! Coming aboard a galaxy, playing there and going: what each thing a player says does, and who is
//! told of it. The same for everyone, whether they are heard over the network or play alone.

use mmo_protocol::{
    ClientMessage, PROTOCOL_VERSION, ServerMessage, VoxelEdit, Welcome, is_valid_name, logic::Kind,
    small::SmallEdit, sol::STATION_NAME,
};

use crate::galaxy::{Carving, Galaxy, ShipEdit};

/// Whom a piece of news is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum To {
    /// Whoever it comes from, alone.
    Them,
    /// Everyone but them.
    Others,
    Everyone,
}

pub type Told = Vec<(To, ServerMessage)>;

/// Someone who has come aboard.
pub struct Arrival {
    /// The number of their connection.
    pub presence: u64,
    pub welcome: Welcome,
    /// Who else is there: told to them alone, right after the welcome.
    pub others: Vec<ServerMessage>,
    pub told: Told,
}

/// Why a player cannot come in, if they cannot.
pub fn refusal(galaxy: &Galaxy, protocol: u32, name: &str, bot: bool) -> Option<String> {
    if protocol != PROTOCOL_VERSION {
        Some(format!(
            "this galaxy speaks protocol {PROTOCOL_VERSION}, the game speaks {protocol}: update the game"
        ))
    } else if !is_valid_name(name) {
        Some("names are 3 to 24 letters, digits, - or _".to_string())
    } else if galaxy.name_taken(name, bot) {
        Some(format!("{name} is someone else's name here: pick another"))
    } else {
        None
    }
}

/// A player comes aboard. `from` says where they are heard from, in the log.
pub fn come(galaxy: &mut Galaxy, name: &str, bot: bool, from: &str) -> Arrival {
    let (welcome, out, news) = galaxy.arrive(name, bot);
    let (presence, others) = galaxy.come_aboard(name, bot);
    let mut told = Vec::new();
    // (Who only looks on comes unseen.)
    if !galaxy.is_ghost(presence) {
        told.push((
            To::Others,
            ServerMessage::Joined {
                presence,
                name: name.to_string(),
                place: welcome.place,
                bot,
            },
        ));
    }
    // Their ship out, for the others (it is in their own welcome).
    if let Some(ship) = out {
        let ship = Box::new(ship);
        told.push((To::Others, ServerMessage::ShipAdded { ship }));
    }
    told.extend(news.into_iter().map(|message| (To::Others, message)));
    // Back at the controls they held.
    for ship in welcome
        .ships
        .iter()
        .filter(|s| s.pilot.as_deref() == Some(name))
    {
        println!("{from}: {name}: back at the controls of ship {}", ship.id);
        let (ship, pilot) = (ship.id, ship.pilot.clone());
        told.push((To::Others, ServerMessage::Piloted { ship, pilot }));
    }
    println!(
        "{from}: {name} comes aboard {STATION_NAME}{}",
        if welcome.place.is_none() {
            ", first arrival"
        } else {
            ""
        }
    );
    Arrival {
        presence,
        welcome,
        others,
        told,
    }
}

/// A player goes, however it came: whatever ship they piloted, they leave, until they return.
pub fn go(galaxy: &mut Galaxy, presence: u64, name: &str) -> Told {
    let mut told: Told = galaxy
        .let_go(presence, name)
        .into_iter()
        .map(|(ship, pilot)| (To::Everyone, ServerMessage::Piloted { ship, pilot }))
        .collect();
    let ghost = galaxy.is_ghost(presence);
    let stowed = galaxy.leave(presence);
    if !ghost {
        told.push((To::Others, ServerMessage::Left { presence }));
    }
    if let Some(ship) = stowed {
        told.push((To::Everyone, ServerMessage::ShipRemoved { ship }));
    }
    told.extend(
        galaxy
            .gone(name)
            .into_iter()
            .map(|message| (To::Everyone, message)),
    );
    told
}

/// Whether a bot listens to that: not to how others move, nor to what they lay.
pub fn told_to_bots(message: &ServerMessage) -> bool {
    !matches!(
        message,
        ServerMessage::Walked { .. }
            | ServerMessage::ShipMoved { .. }
            | ServerMessage::Edited { .. }
            | ServerMessage::Carved { .. }
            | ServerMessage::WorldPut { .. }
            | ServerMessage::Dug { .. }
            | ServerMessage::Holes { .. }
            | ServerMessage::Burst { .. }
            | ServerMessage::Cracks { .. }
            | ServerMessage::Shot { .. }
            | ServerMessage::Struck { .. }
            | ServerMessage::Vitals { .. }
            | ServerMessage::Fronts { .. }
            | ServerMessage::Wreck { .. }
            | ServerMessage::WreckGone { .. }
    )
}

/// A tick of what goes on by itself, [`mmo_protocol::logic::RATE`] times a second: every grid's
/// logic, the ships that stop, and those that move without a pilot.
pub fn tick(galaxy: &mut Galaxy) -> Vec<ServerMessage> {
    galaxy.tick_senses();
    let mut told = galaxy.tick_logic();
    told.extend(
        galaxy
            .tick_stops()
            .into_iter()
            .map(|(ship, place)| ServerMessage::ShipPlaced { ship, place }),
    );
    told.extend(galaxy.tick_moves());
    told.extend(galaxy.tick_perils());
    told.extend(galaxy.tick_war());
    told
}

/// What a player says once aboard.
pub fn hear(
    galaxy: &mut Galaxy,
    presence: u64,
    name: &str,
    bot: bool,
    from: &str,
    message: ClientMessage,
) -> Told {
    let mut told = Vec::new();
    // (Refused to who looks on: nothing more is heard of it.)
    if !galaxy.allows(name, &message) {
        return told;
    }
    does(galaxy, presence, name, from, message, &mut told);
    if !bot {
        told.extend(
            galaxy
                .take_told(name)
                .into_iter()
                .map(|message| (To::Them, message)),
        );
    }
    told
}

fn tracing() -> bool {
    std::env::var_os("MMO_TRACE").is_some()
}

fn does(
    galaxy: &mut Galaxy,
    presence: u64,
    name: &str,
    from: &str,
    message: ClientMessage,
    told: &mut Told,
) {
    // A ship as it is now, to show everyone.
    let ship_of = |galaxy: &Galaxy, id: Option<u64>| id.and_then(|id| galaxy.ship(id));
    match message {
        ClientMessage::Moved { place } => {
            if galaxy.moved(presence, name, place) {
                told.push((To::Others, ServerMessage::Walked { presence, place }));
            } else if tracing() {
                println!("{from}: {name}: move refused {place:?}");
            }
        }
        ClientMessage::Lift { to } => {
            if let Some(place) = galaxy.lift(presence, name, to) {
                told.push((To::Others, ServerMessage::Walked { presence, place }));
                told.push((To::Them, ServerMessage::Lifted { place }));
            }
        }
        ClientMessage::QuestDone { quest } => {
            println!("{from}: {name} completed quest {quest}");
            galaxy.quest_done(name, &quest);
        }
        // (One that holds a world says which: `PutWorld`.)
        ClientMessage::Edit {
            edit: VoxelEdit { voxel, .. },
        }
        | ClientMessage::Carve {
            edit: SmallEdit { voxel, .. },
        } if Kind::of(voxel) == Some(Kind::World) => {}
        ClientMessage::Found { voxel, .. } if Kind::of(voxel) == Some(Kind::World) => {}
        ClientMessage::MakeWorld {
            ship,
            from: a,
            to: b,
            name: called,
        } => {
            if let Some(world) = galaxy.make_world(presence, name, ship, (a, b), &called) {
                println!("{from}: {name} puts {:?} cells in a block", world.size);
                let world = Box::new(world);
                told.push((To::Them, ServerMessage::Made { world }));
            }
        }
        ClientMessage::MakeGalaxy { galaxy: which } => {
            if let Some(world) = galaxy.make_galaxy(name, which) {
                let world = Box::new(world);
                told.push((To::Them, ServerMessage::Made { world }));
            }
        }
        ClientMessage::PutWorld { ship, at, world } => {
            let put = galaxy.put_world(presence, name, ship, at, world);
            match put {
                Ok(()) => told.push((To::Everyone, ServerMessage::WorldPut { ship, at, world })),
                Err(still) => told.extend(still.into_iter().map(|message| (To::Them, message))),
            }
        }
        ClientMessage::AskWorld { world } => {
            if let Some(world) = galaxy.world(world) {
                let world = Box::new(world.clone());
                told.push((To::Them, ServerMessage::World { world }));
            }
        }
        ClientMessage::Edit { edit } if edit.ship.is_none() => {
            match galaxy.edit_as(name, edit) {
                Ok(()) => told.push((To::Others, ServerMessage::Edited { edit })),
                // Not paid for: as it was, for them.
                Err(Some(edit)) => told.push((To::Them, ServerMessage::Edited { edit })),
                Err(None) => {}
            }
        }
        ClientMessage::Edit { edit } => match (galaxy.edit_ship_as(name, edit), edit.ship) {
            (Ok(ShipEdit::Taken), _) => told.push((To::Others, ServerMessage::Edited { edit })),
            (Err(Some(edit)), _) => told.push((To::Them, ServerMessage::Edited { edit })),
            (Ok(ShipEdit::Removed), Some(ship)) => {
                println!("{from}: {name} took ship {ship} apart");
                told.push((To::Everyone, ServerMessage::ShipRemoved { ship }));
            }
            _ => {}
        },
        ClientMessage::Carve { edit } => match (galaxy.carve_as(name, edit), edit.ship) {
            (Carving::Taken, _) => told.push((To::Others, ServerMessage::Carved { edit })),
            (Carving::Refused(still), _) => {
                told.extend(still.into_iter().map(|message| (To::Them, message)));
            }
            (Carving::Removed, Some(ship)) => {
                told.push((To::Everyone, ServerMessage::ShipRemoved { ship }));
            }
            (Carving::Removed, None) => {}
        },
        ClientMessage::NewShip { place, drone } => {
            let id = if drone {
                galaxy.new_drone_as(name, place)
            } else {
                galaxy.new_ship(name, place)
            };
            if let Some(ship) = ship_of(galaxy, id) {
                println!("{from}: {name} starts {} (ship {})", ship.name, ship.id);
                let ship = Box::new(ship);
                told.push((To::Everyone, ServerMessage::ShipAdded { ship }));
            }
        }
        ClientMessage::Sentry { place } => {
            let id = galaxy.new_sentry(name, place);
            if let Some(ship) = ship_of(galaxy, id) {
                println!("{from}: {name} sets a sentry (ship {})", ship.id);
                let ship = Box::new(ship);
                told.push((To::Everyone, ServerMessage::ShipAdded { ship }));
            }
        }
        ClientMessage::CopyShip { ship } => {
            let id = galaxy.copy_ship(presence, name, ship);
            if let Some(ship) = ship_of(galaxy, id) {
                println!(
                    "{from}: {name} copies a ship into {} (ship {})",
                    ship.name, ship.id
                );
                let ship = Box::new(ship);
                told.push((To::Everyone, ServerMessage::ShipAdded { ship }));
            }
        }
        ClientMessage::Redraw { design } => {
            let id = galaxy.redraw(presence, name, design);
            if let Some(ship) = ship_of(galaxy, id) {
                let ship = Box::new(ship);
                told.push((To::Everyone, ServerMessage::Redrawn { ship }));
            }
        }
        ClientMessage::Rebuild { design } => {
            let id = galaxy.rebuild(presence, name, design);
            if let Some(ship) = ship_of(galaxy, id) {
                println!("{from}: {name} has {} made anew", ship.name);
                let ship = Box::new(ship);
                told.push((To::Everyone, ServerMessage::Redrawn { ship }));
            }
        }
        ClientMessage::Found {
            frame,
            voxel,
            height,
        } => {
            let id = galaxy.found_as(presence, name, frame, voxel, height);
            if let Some(base) = ship_of(galaxy, id) {
                println!("{from}: {name} starts {} ({:?})", base.name, frame);
                let ship = Box::new(base);
                told.push((To::Everyone, ServerMessage::ShipAdded { ship }));
            }
        }
        ClientMessage::Pilot { ship: None } if !galaxy.may_leave_controls(name) => {}
        ClientMessage::Pilot { ship } => {
            for (ship, pilot) in galaxy.pilot(presence, name, ship) {
                told.push((To::Everyone, ServerMessage::Piloted { ship, pilot }));
            }
        }
        ClientMessage::ShipMoved { ship, place } => {
            if galaxy.ship_moved(name, ship, place) {
                told.push((To::Others, ServerMessage::ShipMoved { ship, place }));
            } else if tracing() {
                println!("{from}: {name}: ship move refused {place:?}");
            }
        }
        ClientMessage::Mine { ship } => {
            if let Some((ore, mining)) = galaxy.mine(name, ship) {
                told.push((To::Everyone, ServerMessage::Hold { ship, ore, mining }));
            }
        }
        ClientMessage::Unload { ship } => {
            if let Some(ore) = galaxy.unload(name, ship) {
                let hold = ServerMessage::Hold {
                    ship,
                    ore: 0,
                    mining: false,
                };
                told.push((To::Everyone, hold));
                told.push((To::Them, ServerMessage::Account { ore }));
            }
        }
        ClientMessage::Warp { ship, to } => match galaxy.warp(name, ship, to) {
            Some(warp) => {
                println!(
                    "{from}: {name}: ship {ship} warps to beacon {to} ({:.0} s)",
                    warp.duration
                );
                told.push((To::Everyone, ServerMessage::ShipWarped { ship, warp }));
            }
            None if tracing() => println!("{from}: {name}: warp to {to} refused"),
            None => {}
        },
        ClientMessage::Stop { ship } => {
            if let Some(warp) = galaxy.stop(name, ship) {
                println!("{from}: {name}: ship {ship} stops on the way");
                told.push((To::Everyone, ServerMessage::ShipWarped { ship, warp }));
            }
        }
        ClientMessage::Jump { ship } => {
            if let Some(place) = galaxy.jump(name, ship) {
                println!("{from}: {name}: ship {ship} through the portal");
                told.push((To::Everyone, ServerMessage::ShipPlaced { ship, place }));
            }
        }
        ClientMessage::Leap { ship, to } => {
            if let Some(place) = galaxy.leap(name, ship, to) {
                println!("{from}: {name}: ship {ship} leaps to beacon {to}");
                told.push((To::Everyone, ServerMessage::ShipPlaced { ship, place }));
            }
        }
        ClientMessage::Land {
            ship,
            body,
            base,
            spot,
        } => {
            if let Some(warp) = galaxy.land(name, ship, body, base, spot) {
                println!("{from}: {name}: ship {ship} lands at beacon {body}");
                told.push((To::Everyone, ServerMessage::ShipWarped { ship, warp }));
            }
        }
        ClientMessage::Climb { ship } => {
            if let Some(warp) = galaxy.climb(name, ship) {
                println!("{from}: {name}: ship {ship} climbs back to space");
                told.push((To::Everyone, ServerMessage::ShipWarped { ship, warp }));
            }
        }
        ClientMessage::Bookmark { beacon, kept } => galaxy.bookmark(name, beacon, kept),
        ClientMessage::Friend { name: friend, kept } => galaxy.befriend(name, &friend, kept),
        ClientMessage::Find { text } => {
            let found = galaxy.find(name, &text);
            told.push((To::Them, ServerMessage::Known { text, found }));
        }
        ClientMessage::Link { ship, from, to } => {
            if let Some(made) = galaxy.link(presence, ship, from, to) {
                let linked = ServerMessage::Linked {
                    ship,
                    from,
                    to,
                    made,
                };
                told.push((To::Everyone, linked));
            }
        }
        ClientMessage::Press { ship, at } => {
            galaxy.press(presence, ship, at);
        }
        ClientMessage::Gather { cave, at } => {
            if let Some((ore, account, by)) = galaxy.gather(presence, cave, at) {
                let gathered = ServerMessage::Gathered { cave, at, by, ore };
                told.push((To::Everyone, gathered));
                told.push((To::Them, ServerMessage::Account { ore: account }));
            }
        }
        ClientMessage::Dig { plot, stroke } => {
            if galaxy.holds_breath(name) {
                let others = galaxy.breathe(presence, name);
                told.extend(others.into_iter().map(|m| (To::Others, m)));
            }
            if let Some(got) = galaxy.dig(presence, name, plot, stroke) {
                told.push((
                    To::Everyone,
                    ServerMessage::Dug {
                        plot,
                        stroke,
                        by: presence,
                    },
                ));
                if !got.is_empty() {
                    told.push((To::Them, ServerMessage::Haul { got }));
                }
            }
            let loose = galaxy.take_news();
            told.extend(loose.into_iter().map(|m| (To::Everyone, m)));
        }
        ClientMessage::Better { piece } => galaxy.better(name, piece),
        ClientMessage::Fire {
            ship,
            arm,
            way,
            target,
        } => {
            let news = galaxy.fire(name, ship, arm, way, target);
            told.extend(news.into_iter().map(|m| (To::Everyone, m)));
        }
        ClientMessage::Hit {
            ship,
            arm,
            target,
            at,
            shots,
        } => {
            let news = galaxy.shot_landed(name, ship, arm, target, at, shots);
            told.extend(news.into_iter().map(|m| (To::Everyone, m)));
        }
        ClientMessage::Enlist { side } => {
            let service = galaxy.enlist(name, side);
            println!("{from}: {name} fights for {side:?}");
            let paid = None;
            told.push((To::Them, ServerMessage::Service { service, paid }));
        }
        ClientMessage::Breathe => {
            let others = galaxy.breathe(presence, name);
            told.extend(others.into_iter().map(|m| (To::Others, m)));
        }
        ClientMessage::Holes { tile } => {
            let plots = galaxy.holes_swept(tile);
            told.push((To::Them, ServerMessage::Holes { tile, plots }));
        }
        ClientMessage::Mode { mode } => {
            let news = galaxy.set_mode(name, mode);
            // (They know where they are themselves, on this connection as on another.)
            told.extend(news.into_iter().flatten().map(|m| (To::Others, m)));
            let mode = galaxy.mode(name);
            println!("{from}: {name} plays in {}", mode.name(false));
            told.push((To::Them, ServerMessage::Mode { mode }));
            let gear = galaxy.gear(name);
            told.push((To::Them, ServerMessage::Gear { gear }));
        }
        ClientMessage::IgnoreQuests { ignored } => galaxy.ignore_quests(name, ignored),
        ClientMessage::Deal { deal } => {
            if let Some((market, sold)) = galaxy.deal(presence, name, deal) {
                told.push((To::Them, market));
                told.extend(sold.map(|sold| (To::Everyone, sold)));
            }
        }
        ClientMessage::Sow { frame } => {
            let id = galaxy.sow(presence, name, frame);
            if let Some(tree) = ship_of(galaxy, id) {
                println!("{from}: {name} sows a tree ({frame:?})");
                let ship = Box::new(tree);
                told.push((To::Everyone, ServerMessage::ShipAdded { ship }));
            }
        }
        ClientMessage::Hello { .. } => {}
    }
}
