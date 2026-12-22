# Contributing

Thank you for looking. Everglass is early and its API still changes, so small steps work best.

## What helps most

- **Bugs**, with the steps to see them. `--do` and `--picture` make good ones: the command is the report.
- **Trying it on real machines**: Windows and Linux windows, phones and screen readers. The [table in the README](README.md#what-works-today) says what nobody has tried yet.
- **Fixes** for either.

For a new feature or a change of the API, open an issue first and say what you want to build with it. That saves you work that may not fit.

## Before a pull request

```bash
cargo fmt --all --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace
```

- A change of behaviour comes with a test that fails without it.
- The README and `docs/` say what is true after your change.
- The rules of the code are in [AGENTS.md](AGENTS.md). They hold for people and AI agents alike.

You may use AI tools. You are the author of what you send: read it, run it and be able to explain it.

## License

Everglass is under [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), whichever the user picks. Unless you say otherwise, anything you send on purpose to be included is under both, as the Apache-2.0 license defines it, without other terms.

## Security

Problems that could hurt someone go to the [security policy](SECURITY.md)'s private form, not to an issue.
