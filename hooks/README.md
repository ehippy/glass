# Hooks

`claude_mirror.py` is a Claude Code hook that leaves a note on the mirror when a Claude
session needs you (a permission prompt, or waiting for your next message) and clears it once
the session is moving again. It talks only to glassd's `/api/notify`, with the token from
`glassd/notify.token`, never raises, and never waits more than a couple of seconds.

The Codex → Axon status hook that used to live here is gone with Axon.
