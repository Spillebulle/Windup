# Building Windup from source

```sh
git clone https://github.com/Spillebulle/Windup.git
cd Windup
cargo build --release      # target/release/windup(.exe)
```

Rust 1.90 or newer. On Linux, `sh packaging/linux/dependencies.sh` installs
the system libraries on Debian and Ubuntu; elsewhere you need the development
packages for libxkbcommon, Wayland and X11.

The packages, installers and their scripts are described in
[`packaging.md`](packaging.md).

