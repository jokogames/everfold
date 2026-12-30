//! Ships made from others: the one a player was given, in blocks they can change, or a copy of one
//! they built.

use std::collections::BTreeMap;

use mmo_protocol::logic::{Circuit, Kind};
use mmo_protocol::modes::{self, Mode};
use mmo_protocol::nav::{self, Frame};
use mmo_protocol::{ShipPlace, arms, balance, rules};

use super::gear::spent;
use super::{Galaxy, MAX_SHIPS, MAX_SHIPS_EACH, ShipRecord};
use crate::galaxy::distance;

impl Galaxy {
    /// Whether a player may change a ship where it is: at the station, on a platform or on the
    /// ground, anyone's, as ever; out in space, their own.
    pub(super) fn may_rebuild(&self, name: &str, ship: Option<u64>) -> bool {
        (ship.and_then(|id| self.ships.get(&id))).is_none_or(|s| {
            let frame = s.place.frame;
            s.owner == name || frame.has_deck() || matches!(frame, Frame::Ground { .. })
        })
    }

    /// Whether a place out in space is by a ship of theirs.
    pub(super) fn beside_own(&self, name: &str, place: &ShipPlace) -> bool {
        !matches!(place.frame, Frame::Ground { .. })
            && self.ships.values().any(|s| {
                s.owner == name
                    && s.place.frame == place.frame
                    && distance(s.place.position, place.position) <= modes::BESIDE
            })
    }

    /// A drone that fights, whole, turned off. Its id, unless refused as any new ship is, or too
    /// dear.
    pub fn new_sentry(&mut self, name: &str, place: ShipPlace) -> Option<u64> {
        let free = self.mode(name) != Mode::Survival;
        let price = if free { 0 } else { modes::SENTRY_PRICE };
        if self.players.get(name).map_or(0, |r| r.photons) < price {
            self.tell_purse(name);
            return None;
        }
        let id = self.new_ship(name, place)?;
        let (voxels, links) = mmo_protocol::drone::sentry();
        let circuit = Circuit::new(voxels.iter().copied(), links, []);
        self.circuits.insert(Some(id), circuit);
        let ship = self.ships.get_mut(&id)?;
        ship.name = format!("Sentinelle {id} de {name}");
        ship.voxels = voxels.into_iter().collect();
        if price > 0
            && let Some(record) = self.players.get_mut(name)
        {
            record.photons -= price;
            self.tell_purse(name);
        }
        Some(id)
    }

    /// A player has a ship of theirs made again, over it. Its id, unless they are far from it, have
    /// too many, or cannot pay.
    pub fn copy_ship(&mut self, presence: u64, name: &str, ship: u64) -> Option<u64> {
        let from = self.ships.get(&ship)?;
        let here = self.present.get(&presence)?;
        let near = here.frame == from.place.frame
            && distance(here.from, from.place.position) <= modes::COPY_REACH;
        let theirs = (self.ships.values())
            .filter(|s| s.owner == name && !s.starter && !s.base)
            .count();
        if from.owner != name
            || from.base
            || from.tree
            || !near
            || matches!(from.place.frame, Frame::Ground { .. })
            || theirs >= MAX_SHIPS_EACH
            || self.ships.len() >= MAX_SHIPS
        {
            return None;
        }
        let voxels: BTreeMap<[i32; 3], u8> = if from.starter {
            arms::fitted(from.design).into_iter().collect()
        } else {
            // (What is held in a block is not made twice.)
            (from.voxels.iter())
                .filter(|(_, v)| Kind::of(**v) != Some(Kind::World))
                .map(|(at, v)| (*at, *v))
                .collect()
        };
        // Right over it: its feet over the other's roof.
        let heights = || voxels.keys().map(|at| at[1]).chain([0]);
        let tall = heights().max()? - heights().min()?;
        let rise = tall as f32 * 0.25 + 1.0;
        let turn = from.place.rotation.map(f64::from);
        let up = nav::rotate(turn, [0.0, f64::from(rise), 0.0]);
        let position = [0, 1, 2].map(|i| from.place.position[i] + up[i] as f32);
        let inside = |p| from.place.frame == Frame::Station && rules::in_hangar(p);
        if inside(from.place.position) && !inside(position) {
            return None;
        }
        // What it costs.
        let free = self.mode(name) != Mode::Survival;
        let (photons, (ore, asks)) = match (free, from.starter) {
            (true, _) => (0, (0, Vec::new())),
            (_, true) => (modes::HULL_PRICE, (0, Vec::new())),
            _ => (0, balance::price(voxels.values().copied())),
        };
        let has = self.players.get(name).map_or(0, |r| r.photons);
        let goods = (self.players.get(name)).and_then(|r| spent(&r.goods, &asks));
        let Some(goods) = goods.filter(|_| has >= photons && self.may_pay(name, ore)) else {
            self.tell_purse(name);
            return None;
        };
        let circuit = if from.starter {
            Circuit::new(voxels.iter().map(|(at, v)| (*at, *v)), [], [])
        } else {
            self.circuits.get(&Some(ship)).cloned().unwrap_or_default()
        };
        let record = ShipRecord {
            name: format!("Vaisseau {} de {name}", theirs + 1),
            owner: name.to_string(),
            place: ShipPlace {
                position,
                ..from.place
            },
            voxels,
            starter: false,
            design: None,
            fresh: false,
            hold: 0.0,
            gas: BTreeMap::new(),
            base: false,
            tree: false,
            small: from.small.clone(),
        };
        let id = self.next_ship.max(1);
        self.next_ship = id + 1;
        self.ships.insert(id, record);
        if !circuit.is_empty() {
            self.circuits.insert(Some(id), circuit);
        }
        if let Some(record) = self.players.get_mut(name) {
            record.photons -= photons;
            record.goods = goods;
        }
        self.pay(name, ore);
        self.tell_purse(name);
        self.dirty = true;
        Some(id)
    }
}
