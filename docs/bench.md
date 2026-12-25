# Bench

Commands:

```
glint-cli bench                    # mock suite, no model, no real input
glint-cli measure --runs 20        # p50 and p95 of controls and capture; sends no input, saves no picture
glint-cli bench --provider local-fake # llama-server on the fake desktop, or --url and --model
glint-cli bench --provider chatgpt # the hard set with the signed-in ChatGPT account, no real input
glint-cli bench --provider local   # llama-server + Qwen3VL-2B, reads the screen, sends no input
```

Raw rows: `bench/results/*.csv`. Measured 2026-12-22 on an AMD Ryzen 5 9600X, release build.

## Mock suite

Fifty-two tasks on a fake desktop: the 20 core tasks, 10 tuning tasks (`tune`), 10 held-out tasks
(`held`) and 12 tasks for the command round (`new`). Tune and held have English and Indonesian goals, popups, scrolling, long lists and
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

- One core task stays unfinished by design: the small model never clicks "Accept".
- The held tasks were written by the same author as the fixes, before tuning. Treat them as a weak check.
- Seconds per step: not measured. The mock time is mostly the agent waiting for the screen.
- Files `mock.csv`, `mock-batched.csv`, `mock-local.csv` in `bench/results` are from the older harness.

### Command round, 2026-12-23

The `new` tasks were written before the changes. Totals over three modes. "Before" is the state after
round 7 above.

| Set | Passed | Wrong actions | Model calls | Input tokens |
|---|---|---|---|---|
| new (12 tasks) | 18/36 to 36/36 | 12 to 0 | 36 to 15 | 47142 to 13134 |
| core, tune, held | 118/120 to 119/120 | 0 to 0 | 246 to 242 | 291092 to 279503 |
| all | 136/156 to 155/156 | 12 to 0 | 282 to 257 | 338234 to 292637 |

| Round | Change | Result on all rows |
|---|---|---|
| 1 | Site search, site open and tab commands need no model | 149 passed, 3 wrong |
| 2 | "open the X page" and "buka halaman X" click the one exact control | 152 passed, 0 wrong |
| 3 | Long lists rank controls by word forms and Indonesian words | 155 passed, 0 wrong |
| 4 | No first screenshot when a rich list holds a word of the goal | tokens down, passes equal |

The loop stopped after round 4. No further change had a number that the mock suite can show.

Not tested: whether a real model stays accurate without the first screenshot (round 4). The mock
model does not look at pictures. The model can call `screenshot` to get one.

### Speech and safety round, 2026-12-23

Mock suite after the typo, hand-off, sum, window lock and browser changes: core 20/20, small model 19/20
(the "Accept" task), held 10/10, new 12/12. That run had one wrong action in the tune task `id-multi`
(an app launch where a control with that name was on screen). That rule is changed; rerun to confirm.
Not measured: a real model.

## Real model on the fake desktop

Measured 2026-12-25 on an AMD Ryzen 5 9600X with a GTX 1080 Ti. The 2B model runs on the CPU in the bundled
`llama-server`. The 4B model runs on the GPU in Ollama. "Old" is commit `b3bdcd0`, "new" is the small-model loop
after round 8. Token counts are estimates. A task fails when it has one wrong action or does not reach its end.

The `fresh` set has 40 tasks that another author wrote without a look at the engine rules.

| Model, set | Passed, old to new | Wrong actions | Model calls | Input tokens | ms per step |
|---|---|---|---|---|---|
| 2B, fresh | 3/40 to 26/40 | 171 to 9 | 168 to 71 | 25387 to 10076 | 1794 to 1074 |
| 4B, fresh | 26/40 to 31/40 | 6 to 3 | 116 to 71 | 17215 to 10119 | 5925 to 812 |
| 2B, core + tune + held + new | not finished in 280 s, to 50/52 | to 3 | to 60 | to 7626 | to 823 to 995 |
| 4B, core + tune + held + new | not finished in 290 s, to 50/52 | to 0 | to 58 | to 7355 | to 600 to 796 |
| 8B on the GPU, fresh | not measured, to 32/40 | to 3 | to 71 | to 10064 | to 1021 |

### Rounds

| Round | Change | 2B, 52 tasks | 4B, 52 tasks |
|---|---|---|---|
| 1 | A closed thinking block for Ollama: 13 output tokens per step, not 130. The engine ends the task | not valid | 42 |
| 2 | The block goes to Ollama only, because `llama-server` refuses it | 38 | |
| 3 | Look further down before a guess. No "Cancel" or "Decline" unless the goal says it | | 47 |
| 4 | The engine takes the text of a search from the goal. Text that the user did not say is not typed | 48 | 49 |
| 5 | "find the language button" names a control, not a search | 49 | |
| 6 | Stop after a click that gives no effect. A text field is first for a text goal | 50 | 50 |
| 7, 8 | A text field is known by its role. After the text, only Enter or a named button | 50 | 50 |

On `fresh`, the first run gave 27 (2B) and 30 (4B) with 11 and 5 wrong actions. Rounds 7 and 8 were made after that
run and changed this to 26 and 31 with 9 and 3. Thus the first run is the clean check, and the set is no longer unseen.

### Limits

- The fake desktop has no pictures. Real programs have more controls and slower changes.
- The model still picks a near name at times: "Change password" for a two-factor goal.
- "Log out of all other sessions" is refused. A small model may not click a control with that risk.
- The 8B model passes 32 of 40 fresh tasks and 48 of 52 others, and it is slower. The 4B model is the better choice.
- One run for each round. Two runs can differ by one task.

### Second round of the small loop, 2026-12-25

The same computer. "Old" is commit `87fb5a4`. All 162 tasks: the sets above, `unseen` (30) and `last` (40).
The time is the sum for all tasks, with the waits for the screen.

| Model | Passed, old to new | Wrong actions | Model calls | Input tokens | Time |
|---|---|---|---|---|---|
| 2B | 110 to 140 | 48 to 16 | 243 to 141 | 32848 to 29046 | 303 s to 181 s |
| 4B | 124 to 151 | 26 to 8 | 238 to 141 | 32176 to 29070 | 260 s to 170 s |
| 8B | not measured, to 149 | to 10 | to 143 | to 29516 | to 177 s |

These totals are not a clean check, because the rules use failures from every set. The clean check is the first run on
`last`, before any rule used it:

| Model | Passed, old to new | Wrong actions | Input tokens |
|---|---|---|---|
| 2B | 19/40 to 27/40 | 21 to 13 | 7873 to 7911 |
| 4B | 26/40 to 29/40 | 13 to 13 | 7855 to 8143 |

What changed: the model replies `click N`, short examples are in the prompt, the engine scrolls before the first
question, and the engine does a step without the model when the goal names the control or the text.

No local model gets to 100%:

- `nopattern`, `f-devices` and `z-rec` need "Accept", "Log out of all other sessions" and "Record screen". The loop
  does not offer a control with that risk, thus these tasks fail by design.
- The other failures are errors of meaning, for example "Check-in" for "print this ticket". A second question with the
  list in reverse order did not find them: the model gave the same wrong answer again for most of them.
- The 4B model on the CPU is not measured. The Ollama file did not give valid replies in `llama-server`.

## Hard set (ChatGPT, gpt-5.6-luna)

Ten long tasks over five programs of a PC that exists only in memory: mail, a budget sheet, a calendar, a shop and
settings. Prices, stars and mail texts are only in the picture. An update dialog comes up in the middle of some tasks,
and one mail holds a false instruction. A task passes on the state that it leaves. `everything` has seven parts in one goal.

```
glint-cli bench --provider chatgpt --model gpt-5.6-luna --rounds 5   # uses your ChatGPT plan
```

Measured 2026-12-25. "One round" is ten tasks.

| Version | Passed | Model calls | Input tokens, estimate (cached) |
|---|---|---|---|
| First run, one round | 7/10 | | |
| Pixels turned into grid positions, dialogs named | 9/10 | | |
| A repeated click gets a warning, three rounds | 27/30 | 299 | 1782791 (1468525) |
| Names first, 24 pictures in one thread, three rounds | 25/30 | 252 | 2609884 (2452262) |
| Switch states in the list, three rounds | 27/30 | 240 | 2331994 (2106154) |
| Notes on lists with pages, proof before the end, five rounds | 48/50 | 438 | 4535621 (4155458) |
| Hint for text typed behind old text, second look back, three rounds | 29/30 | 252 | 2592862 (2390944) |
| Proof counts only after a new look at the screen, three rounds | 27/30 | 268 | 2762285 (2500674) |
| Effort medium in place of low, three rounds | 29/30 | 295 | 3127049 (2718585) |
| No second mail or payment in the look back, three rounds | 29/30 | 322 | 3491316 (3174650) |
| **No second event or note in the look back, three rounds** | **30/30** | 314 | 3368622 (2948325) |

Two runs of the same version can differ by a few tasks, so 30/30 is not a promise for each run. No run of three or more
rounds had a wrong action. Almost all late failures were in `everything`, the task with seven parts:

- The model wrote its proof from memory. Glint now accepts proof only after a new step.
- In the look back, the model made an item a second time: a mail in one run, an event in one run. Glint now gives one
  warning before it sends, pays or types the same text again. The log does not show if a warning came up in the last run.
- With effort low the model forgot a price or a page more often. Medium needs about 10 to 25% more time for most tasks.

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
