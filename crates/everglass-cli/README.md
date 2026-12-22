# everglass-cli

The `everglass` program: starts, runs, checks and packages [Everglass](https://github.com/NeuralGTR/everglass) apps.

```bash
cargo install everglass-cli
```

```bash
everglass new my-app
```

In the app's folder, `everglass dev` runs it, and builds and restarts it when a file changes. `everglass check` audits it and `everglass bundle` makes the program to ship.

**Status: early.** Everglass and this program will change.

## License

MIT or Apache-2.0, as you like.
