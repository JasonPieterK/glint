# Bench

Commands:

```
glint-cli bench                    # mock suite, no model, no real input
glint-cli bench --provider local   # llama-server + Qwen3VL-2B, reads the screen, sends no input
```

Raw rows: `bench/results/*.csv`. Measured 2026-12-22 on an AMD Ryzen 5 9600X, release build.

## Mock suite

Seven tasks on a fake 1080p desktop. A script stands in for the model. Token counts are estimates.

| Run | Passed | Model calls | Input tokens | Request bytes |
|---|---|---|---|---|
| hybrid off | 7/7 | 24 | 50138 | 2138359 |
| hybrid on | 7/7 | 5 | 13200 | 1116469 |

- The hybrid run is the best case: the script sends every step in one correct reply. A real model does worse.
- Two of the seven tasks ("click Search", "open notepad") use no model in both runs.
- The ms values in the CSV time Glint only, not a model. They say nothing about real reply time.
- There is no measurement from before these changes, so this file claims no saving against the old build.

## Local model (Qwen3VL-2B, Q4)

One run on one real screen. The result depends on what is on the screen.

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

This lets the local model take single clicks and lets the cloud model send several steps in one reply.
Approvals still apply. These run without a model whether hybrid is on or off: the built-in commands and
"click NAME" with one exact match.
