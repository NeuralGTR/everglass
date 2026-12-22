# Use with agents

Every app you make can be used by an AI agent, with nothing added. An agent reads the screen as text, presses and types with the same steps as your tests, takes pictures, and runs the audit.

## From the command line

```bash
cargo run -- --look
```

```bash
cargo run -- --do 'fill #draft = Milk' --do 'key enter' --picture out.png
```

```bash
cargo run -- --audit-everywhere
```

## As a server

`--agent` serves the running app over the Model Context Protocol, through standard input and output. Register that command with your agent's program. For most of them it is a file like this:

```json
{
  "mcpServers": {
    "my-app": { "command": "cargo", "args": ["run", "--quiet", "--", "--agent"] }
  }
}
```

## Make it easy for them

- Give what matters a `key`. It stays the same when words change.
- What helps a screen reader helps an agent: names, roles and states.
- Mark every password, token and private text `secret`. It is covered in the pictures and left out of the text.

An agent has no way around the screen. It can press only what a person could press, and is told what covers a button when something does.

Without a window the app is the real one: a step that sends a message to a server sends it. Let agents work with test data, or give the app a way to start with some.

[docs/agents.md](../agents.md) has every step, option and tool.
