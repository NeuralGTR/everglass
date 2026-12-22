# Security policy

Please don't open a public issue for a security problem. On the repository's page, open **Security → Report a vulnerability**: only the maintainers see it.

Say what is affected, how to reproduce it and what someone could do with it. We'll confirm that we got it, keep you posted, and credit you when the fix is out unless you'd rather not be named.

Everglass is early, so fixes go to `main` only.

## What counts

Problems in the code of this repository. Some that matter most here:

- something marked `.secret()` that reaches an agent's text, pictures or recordings
- an agent pressing what a person couldn't reach
- agent mode being on in a program built without the `agent` feature

An app started with `--agent` can be used by whoever started it, as a person at the keyboard could. That is what it is for. An app whose buttons must only be pressed by a person should be built without the `agent` feature.
