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
