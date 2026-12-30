//! The station built a piece at a time, behind the loading screen: a few hundredths of a second
//! each frame, so the bar moves on and a browser, which has one thread for all, never freezes.
//! What comes out is what [`super::spawn_station`] sets in the world.

use bevy::platform::time::Instant;
use bevy::prelude::*;
use std::time::Duration;

use super::deck::Deck;
use super::life::{self, Look};
use super::outside::{self, Made};
use crate::voxel::Grid;

/// Work done in a frame, once begun: no new step after this long.
const A_FRAME: Duration = Duration::from_millis(30);

#[derive(Resource, Default)]
pub struct Works {
    /// The deck and all that is aboard.
    insides: Option<Grid>,
    /// The bodies of those who live there, and the looks still to make, once known.
    people: Vec<(Look, Mesh)>,
    looks: Option<Vec<Look>>,
    /// The pieces of the station outside, in their order, the last one perhaps without all its
    /// meshes.
    outside: Vec<Made>,
    /// The regions of the last piece that have no mesh yet, and how many it has in all.
    regions: Vec<IVec3>,
    of: usize,
    /// How long each piece took: its voxels, then its meshes.
    told: Vec<[Duration; 2]>,
}

impl Works {
    pub fn done(&self) -> bool {
        self.insides.is_some()
            && self.looks.as_ref().is_some_and(Vec::is_empty)
            && self.outside.len() == outside::PIECES
            && self.regions.is_empty()
    }

    /// From 0 to 1.
    pub fn share(&self) -> f32 {
        let begun = usize::from(self.insides.is_some()) + self.outside.len();
        let left = self.regions.len() as f32 / self.of.max(1) as f32;
        let people = self.looks.as_ref().map_or(0.0, |looks| {
            1.0 - looks.len() as f32 / (looks.len() + self.people.len()).max(1) as f32
        });
        (begun as f32 - left + people) / (outside::PIECES + 2) as f32
    }

    /// The next thing to do: the voxels of a piece, or the meshes of one of its regions.
    fn step(&mut self, deck: &Deck) {
        let since = Instant::now();
        if self.insides.is_none() {
            self.insides = Some(super::build::station(deck));
            self.told.push([since.elapsed(), Duration::ZERO]);
        } else if self.looks.is_none() {
            self.looks = Some(life::looks(&deck.npcs));
        } else if let Some(look) = self.looks.as_mut().and_then(Vec::pop) {
            self.people.push((look, life::body(look.0, look.1, look.2)));
        } else if let (Some(region), Some(made)) = (self.regions.pop(), self.outside.last_mut()) {
            let meshes = made.grid.region_meshes(region);
            made.meshes.extend(meshes);
            if let Some([_, meshing]) = self.told.last_mut() {
                *meshing += since.elapsed();
            }
        } else {
            let grid = outside::piece(self.outside.len(), &self.outside);
            self.regions = grid.regions().into_iter().collect();
            self.of = self.regions.len();
            self.outside.push(Made {
                grid,
                meshes: Vec::new(),
            });
            self.told.push([since.elapsed(), Duration::ZERO]);
        }
        if self.done() {
            let told: Vec<String> = (self.told.iter())
                .map(|[voxels, meshes]| format!("{}+{}", voxels.as_millis(), meshes.as_millis()))
                .collect();
            info!("station built, voxels+meshes in ms: {}", told.join(" "));
        }
    }

    /// A frame's worth.
    pub fn advance(&mut self, deck: &Deck) {
        let since = Instant::now();
        while !self.done() && since.elapsed() < A_FRAME {
            self.step(deck);
        }
    }

    /// All of it, whatever is left done at once.
    pub fn finish(mut self, deck: &Deck) -> (Grid, Vec<(Look, Mesh)>, Vec<Made>) {
        while !self.done() {
            self.step(deck);
        }
        let insides = self.insides.unwrap_or_else(|| Grid::new(1.0));
        (insides, self.people, self.outside)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The bar never goes back, each step does something, and all of the station is there.
    #[test]
    fn the_works_go_on_to_their_end() {
        let deck = Deck::default();
        let mut works = Works::default();
        let mut share = works.share();
        assert!(share == 0.0 && !works.done());
        while !works.done() {
            works.step(&deck);
            assert!(works.share() >= share - 1e-6, "back from {share}");
            share = works.share();
        }
        assert!((share - 1.0).abs() < 1e-6);
        let (insides, people, outside) = works.finish(&deck);
        assert_eq!(people.len(), life::looks(&deck.npcs).len());
        assert!(insides.bounds().is_some());
        assert_eq!(outside.len(), outside::PIECES);
        for (n, made) in outside.iter().enumerate() {
            assert!(!made.meshes.is_empty(), "piece {n}");
            assert_eq!(made.meshes.len(), made.grid.meshes().len(), "piece {n}");
        }
    }
}
