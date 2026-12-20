# quadtop

[![PR](https://github.com/Jonesie/quadtop/actions/workflows/pr.yml/badge.svg)](https://github.com/Jonesie/quadtop/actions/workflows/pr.yml)

Four live charts for a text screen: CPU, memory, disk and network. Nothing else.

It suits a server with a monitor plugged in, and works just as well over SSH.

![quadtop showing CPU, memory, disk and network charts](screenshots/quadtop-web1-fake-cpu.png)

*The CPU readings in this screenshot are sample data.*

```
┌ CPU 12% ────────────────────────────┐┌ Memory 25%  3.8 GB of 15.6 GB ──────┐
│                                     ││                                     │
│                       █             ││                                     │
│                       █▄▄▄▄         ││▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄│
│▄▄▄▄ ▄▄ ▄▄▄▄▄▄▄▄▄ ▄▄▄▄▄██████▄▄▄▄▄▄▄▄││█████████████████████████████████████│
└ 8 cores, load 0.29 ─────────────────┘└ swap 0% ────────────────────────────┘
┌ Disk ───────────────────────────────┐┌ Network ────────────────────────────┐
│read 215 KB/s      write 8.3 MB/s    ││down 149 KB/s      up 2.7 MB/s       │
│     █                        █      ││     █                        █      │
│     █                       ██      ││     █▄                       █▄     │
│  ▄  █▄         ▄   ▄       ▄██   ▄  ││▄▄▄▄▄██▄▄▄▄▄▄▄     ▄▄▄▄▄▄▄▄▄▄▄██▄▄▄▄▄│
└ / 64%  /srv/data 1% ────────────────┘└ enp14s0 ────────────────────────────┘
```

## Install

Linux only.

**Download:** get the latest build from [Releases](https://github.com/Jonesie/quadtop/releases): `x86_64` for Intel and AMD, `aarch64` for 64-bit ARM such as a Raspberry Pi. It is a single file with no dependencies.

**Nix:** try it without installing:

```bash
nix run github:Jonesie/quadtop
```

**NixOS:** add the flake input, then the package:

```nix
inputs.quadtop.url = "github:Jonesie/quadtop";

# in your configuration
environment.systemPackages = [ inputs.quadtop.packages.x86_64-linux.default ]; # or aarch64-linux
```

**Cargo:**

```bash
cargo install --git https://github.com/Jonesie/quadtop
```

## Use

```bash
quadtop
```

| Option | Meaning |
|---|---|
| `-i`, `--interval SECONDS` | Time between readings, 0.1 to 3600. Default 1. |
| `-h`, `--help` | Show help |
| `-V`, `--version` | Show the version |

Press `q`, `Esc` or `Ctrl-C` to quit. To run it on another machine, give SSH a terminal: `ssh -t server quadtop`.

## What the charts show

Each column is one reading, with the newest on the right.

- **CPU** is the average over all cores, from 0 to 100%. Waiting for a disk counts as idle.
- **Memory** is what programs are using, from 0 to 100%. Cache that Linux can give back is not counted.
- **Disk** is bytes read and written by all physical disks. Mirrored disks count each copy. The bottom line shows how full each filesystem is.
- **Network** is traffic on physical network cards. Docker bridges and VPNs are left out, because their traffic passes through a card anyway.

Disk and network charts scale to the highest value on show, which appears as the peak when there is room.

On the Linux text console (`TERM=linux`) the bars use only characters its built-in font has. Other terminals get finer bars.

## Develop

```bash
cargo test
cargo run
```

Pull requests are checked for formatting, lint, tests and the Nix build. To release, set the version in `Cargo.toml`, merge, then push a matching tag:

```bash
git tag v0.2.0 && git push origin v0.2.0
```

## Support

If quadtop is useful to you, you can [buy me a coffee](https://www.buymeacoffee.com/jonesie).

<a href="https://www.buymeacoffee.com/jonesie"><img src="https://cdn.buymeacoffee.com/buttons/v2/default-yellow.png" alt="Buy Me a Coffee" height="50"></a>

## License

[MIT](LICENSE)
