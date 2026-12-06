# household/: one mirror's private files

The repo is the mirror anyone can build. What makes it *your* mirror — the address of your model
server, where you live, your MQTT broker, plugins nobody else wants, the skills your own agents
use to work on it — goes in a directory beside it, `household/`, which `.gitignore` leaves out.
Make it its own (private) git checkout:

```sh
git clone git@github.com:<you>/<your-household-repo>.git household
```

Every part is optional; glassd and the tools look for each and go on without it.

| Path | What reads it | What it does |
| --- | --- | --- |
| `household/glassd.toml` | glassd at startup | laid over `glassd/glassd.toml` key by key: tables merge, anything else (arrays too) replaces. Relative paths in it resolve against `glassd/`, like the main file's (`readouts_file = "../household/readouts.toml"`). |
| `household/glassd/mod.rs` | `glassd/build.rs` | built into glassd as `crate::household` (`cfg(household)`). It exports `pub fn plugins(cfg: &Config) -> Vec<Arc<dyn Plugin>>`, which run alongside the built-in ones; see [PLUGINS.md](PLUGINS.md). A plugin's own settings go in `[plugin.<name>]` and it reads paths with `cfg.plugin_path(name, key, default)`. |
| `household/evals.toml` | `glassd eval`, `cargo test` | more cases in `glassd/evals/turns.toml`'s format, for the household's rules and plugins |
| `household/abilities.toml` | glassd (help, ambient tips, her prompt) | more groups in `glassd/abilities.toml`'s format, after the repo's |
| anything else | `tools/glass-deploy.sh` | copied to the mirror as `~/glass/household/` on every deploy (its `.git` stays behind) |

After adding a household to a clone that has built before, `touch glassd/build.rs` (or set
`GLASSD_HOUSEHOLD`) so cargo looks again.
