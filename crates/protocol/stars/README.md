# The real stars

The game's sky is made of the stars astronomers have catalogued, each placed where it truly is
(`mmo_protocol::stars`). These files are built by `mmo-starmap` (`crates/starmap`) and are data,
not code: they keep the licences of their sources.

- `bright.bin`: every star brighter than magnitude 8 seen from the Sun, every star within 100
  light years and every star with known planets (about 49 000), in the game's binary format.
- `names.tsv`: the stars' proper names (IAU), and the names of planet-holding stars added from the
  NASA Exoplanet Archive.
- `planets.tsv`: the known planets of other stars, by the catalogue id of their star.
- `galaxies.tsv`: thirteen great near galaxies, by their PGC number, read on their pages of Wikipedia
  (CC BY-SA 4.0), then set against RC3 and the catalogue below.
- `near.tsv`: the other near galaxies (848), from the Updated Nearby Galaxy Catalog.
- `far.tsv`: the galaxies beyond, from the 2MASS Redshift Survey: placed by their redshift, those of the
  great clusters at the clusters' distances. Types and shapes nobody measured are drawn at random.
- `known.tsv`: the brightest stars of Andromeda and the Triangle and Andromeda's clusters, seen one by
  one. How deep each lies nobody measured: `mmo_protocol::known` says how it is taken to be.

The whole catalogue (`all.bin`, about 2.5 million stars, 52 MB) is built the same way and is not
kept in the repository.

## Sources and licences

- **AT-HYG v4.0**, by David Nash (Astronexus), https://codeberg.org/astronexus/athyg, licensed
  under the Creative Commons Attribution-ShareAlike 4.0 International licence
  (https://creativecommons.org/licenses/by-sa/4.0/). It combines Tycho-2 (ESA, Høg et al. 2000),
  Gaia DR3 (ESA/Gaia/DPAC), Hipparcos (ESA) and the HYG database. `bright.bin` and `names.tsv` are
  adapted from it (selected, reprojected to the game's frame and packed), and are shared under the
  same licence: CC BY-SA 4.0.
- **NASA Exoplanet Archive**, Planetary Systems Composite Parameters table
  (https://exoplanetarchive.ipac.caltech.edu/), downloaded on 2026-12-21. This research has made
  use of the NASA Exoplanet Archive, which is operated by the California Institute of Technology,
  under contract with the National Aeronautics and Space Administration under the Exoplanet
  Exploration Program.
- This work has made use of data from the European Space Agency (ESA) mission Gaia
  (https://www.cosmos.esa.int/gaia), processed by the Gaia Data Processing and Analysis Consortium
  (DPAC). Credit: ESA/Gaia/DPAC.

- **Updated Nearby Galaxy Catalog**, Karachentsev, Makarov & Kaisina 2013, AJ 145, 101 (VizieR J/AJ/145/101,
  https://doi.org/10.1088/0004-6256/145/4/101): `near.tsv`, and distances and dust of `galaxies.tsv`.
- **2MASS Redshift Survey**, Huchra et al. 2012, ApJS 199, 26 (VizieR J/ApJS/199/26,
  https://doi.org/10.1088/0067-0049/199/2/26): `far.tsv`.
- **RC3**, de Vaucouleurs et al. 1991 (VizieR VII/155): angles and types of `galaxies.tsv`.
- **LGGS**, Massey, Neugent & Smart 2016, AJ 152, 62 (VizieR J/AJ/152/62); **Revised Bologna Catalogue**, v5,
  Galleti et al. 2004, A&A 416, 917 (VizieR V/143); **PHAT stellar cluster survey**, Johnson et al. 2015,
  ApJ 802, 127 (VizieR J/ApJ/802/127): `known.tsv`.
- These were read on 2026-12-30 through the VizieR catalogue access tool, CDS, Strasbourg, France
  (https://doi.org/10.26093/cds/vizier).

## Building them again

```sh
mkdir -p catalogs/athyg catalogs/exoplanets
curl -L -o catalogs/athyg/athyg_40.csv.gz https://codeberg.org/astronexus/athyg/media/branch/main/data/athyg_40.csv.gz
curl -L -o catalogs/exoplanets/pscomppars.csv "https://exoplanetarchive.ipac.caltech.edu/TAP/sync?query=select+pl_name,hostname,hd_name,hip_name,gaia_dr3_id,sy_snum,sy_pnum,pl_orbper,pl_orbsmax,pl_orbeccen,pl_orbincl,pl_rade,pl_bmasse,pl_eqt,pl_dens,st_spectype,st_teff,st_rad,st_mass,st_lum,st_age,ra,dec,sy_dist,sy_vmag+from+pscomppars&format=csv"
cargo run -p mmo-starmap --release -- catalogs/athyg/athyg_40.csv.gz catalogs/exoplanets/pscomppars.csv catalogs/out
cp catalogs/out/shipped/* crates/protocol/stars/
vizier='https://vizier.cds.unistra.fr/viz-bin/asu-tsv?-out.max=unlimited&-out.all&-source='
curl -L -o catalogs/near.tsv "${vizier}J/AJ/145/101"
curl -L -o catalogs/far.tsv "${vizier}J/ApJS/199/26/table3"
cargo run -p mmo-starmap --release -- near catalogs/near.tsv crates/protocol/stars/near.tsv
cargo run -p mmo-starmap --release -- far catalogs/far.tsv crates/protocol/stars/far.tsv
curl -L -o catalogs/lggs.tsv "${vizier}J/AJ/152/62/catalog&Mm=1&-out.add=_RAJ2000,_DEJ2000"
curl -L -o catalogs/rbc5.tsv "${vizier}V/143"
curl -L -o catalogs/ap.tsv "${vizier}J/ApJ/802/127/table2"
cargo run -p mmo-starmap --release -- known catalogs/lggs.tsv catalogs/rbc5.tsv catalogs/ap.tsv crates/protocol/stars/known.tsv
```
