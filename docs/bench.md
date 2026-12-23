# Bench

Commands:

```
glint-cli bench                    # mock suite, no model, no real input
glint-cli bench --provider local-fake # llama-server on the fake desktop, or --url and --model
glint-cli bench --provider local   # llama-server + Qwen3VL-2B, reads the screen, sends no input
```

Raw rows: `bench/results/*.csv`. Measured 2026-12-22 on an AMD Ryzen 5 9600X, release build.

## Mock suite

Forty tasks on a fake desktop: the 20 core tasks, 10 tuning tasks (`tune`) and 10 held-out tasks
(`held`). Tune and held have English and Indonesian goals, popups, scrolling, long lists and
distractors. Each runs in three modes. A script or a perfect picker stands in for the model, so these
numbers test the agent, not a model. Token counts are estimates. Measured 2026-12-23.

A scripted reply with one click by name now counts only if that name was in the list the model got.
"Before" is the old `glint-core` under this same harness.

| Set, mode | Passed | Wrong actions | Model calls | Input tokens |
|---|---|---|---|---|
| core, one call per reply | 20/20 to 20/20 | 0 to 0 | 48 to 48 | 104628 to 90669 |
| core, all calls in one reply | 20/20 to 20/20 | 0 to 0 | 27 to 27 | 58907 to 51055 |
| core, perfect small model | 19/20 to 19/20 | 0 to 0 | 42 to 42 | 4459 to 3529 |
| tune, one call per reply | 8/10 to 10/10 | 2 to 0 | 23 to 28 | 50327 to 53356 |
| tune, all calls in one reply | 8/10 to 10/10 | 2 to 0 | 8 to 10 | 17435 to 18998 |
| tune, perfect small model | 5/10 to 10/10 | 2 to 0 | 20 to 28 | 2344 to 2614 |
| held, one call per reply | 9/10 to 9/10 | 1 to 0 | 25 to 26 | 54652 to 49373 |
| held, all calls in one reply | 9/10 to 10/10 | 1 to 0 | 9 to 10 | 19587 to 18985 |
| held, perfect small model | 8/10 to 10/10 | 1 to 0 | 24 to 27 | 2827 to 2513 |

Totals in the tune set rise because more tasks now run to the end. Over all nine rows, input tokens per
model call fall from about 1395 to 1183.

### Rounds

Totals over all nine rows (120 task runs).

| Round | Change | Passed | Wrong | Calls | Input tokens | Kept |
|---|---|---|---|---|---|---|
| Before | none | 106 | 9 | 226 | 315166 | |
| 1 | "open the X page" is no longer an app launch | 114 | 0 | 241 | 334677 | yes |
| 2 | A long control list keeps the rows that share a word with the goal | 115 | 0 | 242 | 337157 | yes |
| 3 | Small model can scroll; Indonesian words rank English controls | 118 | 0 | 246 | 338852 | yes |
| 4 | Shorter tool schema and small-model prompt | 118 | 0 | 246 | 293386 | yes |
| 5 | The `[Button]` role is left out of the list | 118 | 0 | 246 | 291092 | yes |
| 6 | No screenshot after a scroll | 118 | 0 | 246 | 291092 | no |
| 7 | Control names cut at 24 characters, not 40 | 118 | 0 | 246 | 291092 | no |

The loop stopped after rounds 6 and 7 gave no gain.

### Limits

- One held task still fails in one mode: "network adapter page" does not keep the row "Adapters" past
  row 60, because the list match needs the exact word.
- One core task stays unfinished by design: the small model never clicks "Accept".
- The held tasks were written by the same author as the fixes, before tuning. Treat them as a weak check.
- The shorter prompt and schema are not tested on a real model. A small model can do worse with less text.
- Seconds per step: not measured. The mock time is mostly the agent waiting for the screen.
- Files `mock.csv`, `mock-batched.csv`, `mock-local.csv` in `bench/results` are from the older harness.

## Real model on the fake desktop

Not measured. FortniteClient was running, so no model was loaded. To run later:

```
glint-cli bench --provider local-fake
glint-cli bench --provider local-fake --url http://127.0.0.1:11434/v1 --model qwen3-vl:4b
glint-cli bench --provider local-fake --url http://127.0.0.1:11434/v1 --model qwen3-vl:4b --full
```

`--full` gives the model the whole agent loop with screenshots. The fake screenshot has no readable
text, so the model has only the control list.

## Local model (Qwen3VL-2B, Q4)

One run on one real screen, before the 2026-12-23 prompt changes. The result depends on what is on the screen.

| Task group | Passed | Input tokens per task | Time per task |
|---|---|---|---|
| Full agent turn with screenshot | 7/10 | about 2450 to 2530 | 12 to 42 s |
| Pick one named control from the text list | 5/5 | about 490 | 1.2 to 1.7 s |
| Multi-step goals: the model must escalate | 1/5 | about 490 | 1.2 to 1.4 s |

The model clicked a control on four of five goals that one click cannot finish. In a real run Glint would report
such a task as done when the screen changes. For that reason hybrid is off by default.

A second run of the full agent turns gave slightly different passes, so read 7/10 as a rough figure.

## Turn hybrid on

```
glint-cli config set hybrid on
```

This lets the local model take single clicks before the cloud model. A cloud model always may send several
steps in one reply, and each step is checked before it runs. Approvals still apply. These run without a model
whether hybrid is on or off: the built-in commands and "click NAME" with one exact match.
