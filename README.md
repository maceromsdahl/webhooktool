# webhooktool
Modern Discord webhook client built with Rust and [Rune](https://github.com/anomalyco/rune).

## How To Use
Run the desktop app:
```sh
cargo run
```
Run headless unit tests:
```sh
cargo test
```
Render headless PNG snapshots (debug builds include Rune's headless CLI):
```sh
cargo run -- --snap target/snaps/connect-dark.png --scene default
cargo run -- --snap target/snaps/chat-dark.png --scene chat
cargo run -- --snap target/snaps/chat-light.png --scene light
```
Available scenes: `default`, `error-url`, `error-connect`, `connected`, `chat`, `light`, `light-connect`.
