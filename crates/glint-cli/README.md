# glint-cli

Run Glint from a terminal. Add `--json` to any command for one JSON value on stdout. Prompts and progress go to stderr.

Important: a run controls the window in front. Start `run` from a terminal, then bring the target app to the front. Otherwise the agent sees the terminal.

| Command | What it does | Example |
|---|---|---|
| `run "<goal>"` | Run the agent. Approvals are asked on stdin. Ctrl+C stops it. Options: `--provider`, `--model`, `--ask-before`, `--max-steps`, `--dry-run`. | `glint-cli run "open Notepad" --dry-run` |
| `providers` | List providers and whether a key is saved. Keys are never shown. | `glint-cli providers` |
| `models` | List the models of a provider. | `glint-cli models --provider gemini` |
| `set-key ID` | Save an API key. The key is read from stdin, hidden on a terminal. | `glint-cli set-key openai` |
| `doctor` | Check this PC. `--force` runs the update check even within 24 hours. | `glint-cli doctor --force` |
| `update` | Check for a new release. `--install` downloads, verifies and installs it after a y/n prompt. | `glint-cli update --install` |
| `workflow list` | List saved workflows. | `glint-cli workflow list` |
| `workflow run NAME` | Replay a workflow. Asks once; `--yes` skips, `--dry-run` only logs. | `glint-cli workflow run morning --yes` |
| `workflow delete NAME` | Delete a workflow. | `glint-cli workflow delete morning` |
| `config get [KEY]` | Show one setting or all. | `glint-cli config get ask_before` |
| `config set KEY VALUE` | Change a setting. `action_speed` takes `deliberate`, `balanced` or `fast`. `autonomous` can only be changed in the app Settings. | `glint-cli config set action_speed fast` |
| `--version` | Print the version. | `glint-cli --version` |

## Local model paths

When the Whisper and Llama paths in config are empty, glint-cli looks for a `vendor` folder next to the exe, then in the parent folders (so `target\debug` finds the repo `vendor`). It expects `vendor\whisper\whisper-server.exe`, `ggml-base-q5_1.bin`, `vendor\llama\llama-server.exe` and `Qwen3VL-2B-Instruct-Q4_K_M.gguf`.

## Exit codes

| Code | Meaning |
|---|---|
| 0 | Success. A run that ended Done. |
| 1 | Error, failed run, or a doctor FAIL. |
| 2 | Bad usage, or a setting only the app may change. |
| 3 | Run stopped (Ctrl+C or Stop) or hit the step limit. |
