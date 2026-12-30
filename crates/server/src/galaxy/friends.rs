//! Whom each player keeps as a friend, and who is found by their name.

use mmo_protocol::{Known, MAX_FOUND, MAX_FRIENDS, MAX_NAME_CHARS, ServerMessage, tester};

use super::Galaxy;

impl Galaxy {
    /// Another player kept among someone's friends, or no longer. Whoever is newly kept is told,
    /// when they are there.
    pub fn befriend(&mut self, name: &str, friend: &str, kept: bool) {
        // (Whoever never came is nobody's friend, nor is oneself.)
        if friend == name || kept && !self.players.contains_key(friend) {
            return;
        }
        let Some(record) = self.players.get_mut(name) else {
            return;
        };
        let had = record.friends.iter().any(|f| f == friend);
        if had == kept || kept && record.friends.len() >= MAX_FRIENDS {
            return;
        }
        if kept {
            record.friends.push(friend.to_string());
        } else {
            record.friends.retain(|f| f != friend);
        }
        self.dirty = true;
        if kept {
            let by = name.to_string();
            self.tell(friend, ServerMessage::Befriended { by });
        }
    }

    /// Those whose name has that in it, whatever its case: players before bots, those whose name
    /// begins with it first. Those kept for trying the game are found only while they are there.
    pub fn find(&self, name: &str, text: &str) -> Vec<Known> {
        let text = text.trim().to_lowercase();
        if text.is_empty() || text.chars().count() > MAX_NAME_CHARS {
            return Vec::new();
        }
        let there = |who: &str| self.present.values().any(|p| p.name == who && !p.ghost);
        let mut found: Vec<(bool, bool, &String)> = self
            .players
            .iter()
            .filter(|(who, _)| *who != name && (tester(who).is_none() || there(who)))
            .filter_map(|(who, record)| {
                let at = who.to_lowercase().find(&text)?;
                Some((record.bot, at > 0, who))
            })
            .collect();
        found.sort();
        found
            .into_iter()
            .take(MAX_FOUND)
            .map(|(bot, _, who)| Known {
                name: who.clone(),
                bot,
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn friends_are_kept_told_and_found_when_they_are_away() {
        let dir = std::env::temp_dir().join(format!("mmo-friends-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        let mut galaxy = Galaxy::load_or_create(&dir, "test", 1).unwrap();
        for (name, bot) in [("Alice", false), ("Malik", false), ("Alioth", true)] {
            galaxy.arrive(name, bot);
            galaxy.come_aboard(name, bot);
        }
        let names = |galaxy: &Galaxy, text: &str| -> Vec<String> {
            let found = galaxy.find("Alice", text);
            found.into_iter().map(|k| k.name).collect()
        };
        // Players before bots, never oneself.
        assert_eq!(names(&galaxy, "ALI"), ["Malik", "Alioth"]);
        assert!(names(&galaxy, "  ").is_empty() && names(&galaxy, "zz").is_empty());

        galaxy.befriend("Alice", "Malik", true);
        galaxy.befriend("Alice", "Malik", true);
        galaxy.befriend("Alice", "Nobody", true);
        galaxy.befriend("Alice", "Alice", true);
        let by = "Alice".to_string();
        assert_eq!(
            galaxy.take_told("Malik"),
            [ServerMessage::Befriended { by }]
        );
        galaxy.save().unwrap();

        // Kept, and known while nobody is there.
        let mut galaxy = Galaxy::load_or_create(&dir, "test", 1).unwrap();
        let (welcome, ..) = galaxy.arrive("Alice", false);
        assert_eq!(welcome.friends, ["Malik"]);
        assert!(welcome.joins);
        assert_eq!(names(&galaxy, "mal"), ["Malik"]);
        galaxy.befriend("Alice", "Malik", false);
        assert!(galaxy.arrive("Alice", false).0.friends.is_empty());
        std::fs::remove_dir_all(&dir).ok();
    }
}
