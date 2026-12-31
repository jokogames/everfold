# Everfold

A space MMO in our real solar system: build with voxels, fly, and explore at real distances, alone or together.

```bash
./run.sh       # Linux, macOS
```

```powershell
./run.ps1      # Windows
```

This builds in release, starts a local galaxy server and opens the game. `-Debug`, `-Test`,
`-Clients 2`, `-ServerOnly`, `-Online`, `-Web` and the rest are listed by `./run.ps1 -Help`
(`./run.sh --help`, where they are written `--debug`, `--server-only`...).

Landing page: https://jokogames.com/everfold/, the game in the browser at
https://jokogames.com/everfold/play/

`-Web -Solo` (`--web --solo`) plays it alone in the browser, without a server: what itch.io gets.

See [docs/](docs/README.md).

## License

[PolyForm Noncommercial 1.0.0](LICENSE): read it, build it, change it and host your own server, but
not for commercial use. Versions up to 0.24.0 remain under the Unlicense; later ones are under this
license. Third-party assets and data keep their own licenses: see
[the assets](crates/client/assets/CREDITS.md) and [the star catalogues](crates/protocol/stars/README.md).
