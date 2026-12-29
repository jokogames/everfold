//! The game played alone: the galaxy, its bots and the one player in the same program, without a
//! network. The rules are a server's ([`crate::aboard`]); time passes only while [`Solo::live`] is
//! called, once a frame, so the galaxy rests when the page is hidden.

use std::path::Path;

use anyhow::Result;
use mmo_bots::line::here::{Caller, Crew, Gone};
use mmo_protocol::{ClientMessage, PROTOCOL_VERSION, ServerMessage};

use crate::aboard::{self, To, Told};
use crate::galaxy::Galaxy;

/// Who plays, in what is written down.
const HERE: &str = "here";

/// How often the auctions are looked at and the galaxy is kept, seconds: half as often as a server,
/// for keeping takes a frame or two.
const KEEP_EVERY: f64 = 10.0;

/// A tick of the logic is late by so many at most: the rest of a long stop is let go.
const LATE: f64 = 3.0;

/// The first number of the galaxies played alone: the same worlds as the server's.
const SEED: u64 = 0x5EED_0001;

struct Bot {
    line: Caller,
    /// Its presence and its name, once aboard.
    aboard: Option<(u64, String)>,
}

pub struct Solo {
    galaxy: Galaxy,
    name: String,
    /// The player's presence; none if they were refused.
    presence: Option<u64>,
    /// What the player has been told, and not yet heard.
    told: Vec<ServerMessage>,
    crew: Crew,
    bots: Vec<Bot>,
    next_tick: f64,
    next_keep: f64,
    /// Why the galaxy could not be kept, the last time it was tried.
    unkept: Option<String>,
}

impl Solo {
    /// The galaxy kept in `data` (or a new one), with `bots` in it, and `name` coming aboard.
    /// `now`: any clock's seconds, as for [`Solo::live`].
    pub fn begin(data: &Path, name: &str, bots: usize, now: f64) -> Result<Self> {
        let mut galaxy = Galaxy::load_or_create(data, "solo", SEED)?;
        let (mut presence, mut told) = (None, Vec::new());
        match aboard::refusal(&galaxy, PROTOCOL_VERSION, name, false) {
            Some(reason) => told.push(ServerMessage::Rejected { reason }),
            None => {
                let arrival = aboard::come(&mut galaxy, name, false, HERE);
                presence = Some(arrival.presence);
                told.push(ServerMessage::Welcome(Box::new(arrival.welcome)));
                told.extend(arrival.others);
            }
        }
        let mut solo = Self {
            galaxy,
            name: name.to_string(),
            presence,
            told,
            crew: Crew::new(bots),
            bots: Vec::new(),
            next_tick: now,
            next_keep: now + KEEP_EVERY,
            unkept: None,
        };
        solo.keep();
        Ok(solo)
    }

    /// What the player says.
    pub fn say(&mut self, message: ClientMessage) {
        let Some(presence) = self.presence else {
            return;
        };
        let told = aboard::hear(&mut self.galaxy, presence, &self.name, false, HERE, message);
        self.pass_on(presence, told);
    }

    /// What the player has been told since the last time.
    pub fn heard(&mut self) -> Vec<ServerMessage> {
        std::mem::take(&mut self.told)
    }

    /// Lets the galaxy live up to `now`.
    pub fn live(&mut self, now: f64) {
        self.bots_live();
        let step = 1.0 / mmo_protocol::logic::RATE;
        self.next_tick = self.next_tick.max(now - LATE * step);
        while self.next_tick <= now {
            self.next_tick += step;
            for message in aboard::tick(&mut self.galaxy) {
                self.everyone(&message);
            }
        }
        if now >= self.next_keep {
            self.next_keep = now + KEEP_EVERY;
            if let Some(sold) = self.galaxy.tick_market() {
                self.everyone(&sold);
            }
            self.keep();
        }
    }

    /// Why nothing can be kept here, while that is so.
    pub fn unkept(&self) -> Option<&str> {
        self.unkept.as_deref()
    }

    /// Keeps the galaxy as it is, if anything changed.
    pub fn keep(&mut self) {
        self.unkept = self.galaxy.save_if_dirty().err().map(|e| format!("{e:#}"));
    }

    fn bots_live(&mut self) {
        self.crew.live();
        while let Some(line) = self.crew.caller() {
            self.bots.push(Bot { line, aboard: None });
        }
        let mut index = 0;
        while index < self.bots.len() {
            if self.bot_speaks(index) {
                index += 1;
            } else {
                let gone = self.bots.swap_remove(index);
                if let Some((presence, name)) = gone.aboard {
                    let told = aboard::go(&mut self.galaxy, presence, &name);
                    self.pass_on(presence, told);
                }
            }
        }
    }

    /// Hears all a bot has to say; whether it is still there.
    fn bot_speaks(&mut self, index: usize) -> bool {
        loop {
            let message = match self.bots[index].line.listen() {
                Ok(Some(message)) => message,
                Ok(None) => return true,
                Err(Gone) => return false,
            };
            match (self.bots[index].aboard.clone(), message) {
                (Some((presence, name)), message) => {
                    let told = aboard::hear(&mut self.galaxy, presence, &name, true, HERE, message);
                    self.pass_on(presence, told);
                }
                (None, ClientMessage::Hello { protocol, name, .. }) => {
                    let line = &self.bots[index].line;
                    if let Some(reason) = aboard::refusal(&self.galaxy, protocol, &name, true) {
                        line.tell(ServerMessage::Rejected { reason });
                        return false;
                    }
                    let arrival = aboard::come(&mut self.galaxy, &name, true, HERE);
                    line.tell(ServerMessage::Welcome(Box::new(arrival.welcome)));
                    for message in arrival.others {
                        line.tell(message);
                    }
                    self.bots[index].aboard = Some((arrival.presence, name));
                    self.pass_on(arrival.presence, arrival.told);
                }
                (None, _) => return false,
            }
        }
    }

    /// Tells each what is for them of what came of someone's words.
    fn pass_on(&mut self, from: u64, told: Told) {
        for (to, message) in told {
            if to == To::Everyone {
                self.everyone(&message);
                continue;
            }
            let them = to == To::Them;
            if self.presence.is_some_and(|me| (me == from) == them) {
                self.told.push(message.clone());
            }
            for bot in &self.bots {
                if let Some((presence, _)) = bot.aboard
                    && (presence == from) == them
                    && (them || aboard::told_to_bots(&message))
                {
                    bot.line.tell(message.clone());
                }
            }
        }
    }

    fn everyone(&mut self, message: &ServerMessage) {
        if self.presence.is_some() {
            self.told.push(message.clone());
        }
        for bot in self.bots.iter().filter(|b| b.aboard.is_some()) {
            if aboard::told_to_bots(message) {
                bot.line.tell(message.clone());
            }
        }
    }
}

impl Drop for Solo {
    /// The player goes: what they leave is kept.
    fn drop(&mut self) {
        if let Some(presence) = self.presence {
            aboard::go(&mut self.galaxy, presence, &self.name);
        }
        self.keep();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mmo_protocol::Place;
    use mmo_protocol::nav::Frame;

    #[test]
    fn a_player_alone_comes_back_where_they_were() {
        let dir = std::env::temp_dir().join(format!("mmo-solo-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        let mut solo = Solo::begin(&dir, "Alpha", 0, 0.0).unwrap();
        let heard = solo.heard();
        assert!(matches!(&heard[0], ServerMessage::Welcome(w) if w.place.is_none()));
        let place = Place {
            position: [5.0, 0.0, -78.0],
            heading: 1.0,
            frame: Frame::Station,
            drift: None,
        };
        solo.say(ClientMessage::Moved { place });
        // Told to others only, and there is nobody.
        assert!(solo.heard().is_empty());
        solo.live(1.0);
        drop(solo);
        let mut again = Solo::begin(&dir, "Alpha", 0, 0.0).unwrap();
        assert!(matches!(&again.heard()[0], ServerMessage::Welcome(w) if w.place == Some(place)));
        assert_eq!(again.unkept(), None);
        drop(again);
        let mut refused = Solo::begin(&dir, "?", 0, 0.0).unwrap();
        assert!(matches!(
            &refused.heard()[..],
            [ServerMessage::Rejected { .. }]
        ));
        drop(refused);
        std::fs::remove_dir_all(&dir).ok();
    }

    /// Bots come within the minute, by the clock: run by hand (`-- --ignored`).
    #[cfg(not(feature = "online"))]
    #[test]
    #[ignore = "a minute long"]
    fn bots_come_and_go_beside_the_player() {
        let dir = std::env::temp_dir().join(format!("mmo-solo-bots-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        let start = std::time::Instant::now();
        let mut solo = Solo::begin(&dir, "Alpha", 12, 0.0).unwrap();
        let (mut joined, mut walked, mut piloted) = (0, 0, 0);
        let mut longest = 0.0f64;
        while start.elapsed().as_secs() < 80 {
            let before = start.elapsed().as_secs_f64();
            solo.live(before);
            longest = longest.max(start.elapsed().as_secs_f64() - before);
            for message in solo.heard() {
                match message {
                    ServerMessage::Joined { bot: true, .. } => joined += 1,
                    ServerMessage::Walked { .. } => walked += 1,
                    ServerMessage::Piloted { pilot: Some(_), .. } => piloted += 1,
                    _ => {}
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(16));
        }
        println!(
            "{joined} came, {walked} steps, {piloted} at the controls, {longest:.3} s at most"
        );
        assert!(joined >= 12 && walked > 100 && piloted > 0);
        drop(solo);
        std::fs::remove_dir_all(&dir).ok();
    }
}
