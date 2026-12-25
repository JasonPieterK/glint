# Skydive parity: research and requirements

State: 2026-12-24. Glint figures come from a code read. They are estimates until the timing work is done.

## Skydive facts

| Topic | Fact | Source |
|---|---|---|
| Model | GPT-6.1 Terra. It receives live desktop video. | OpenAI |
| Speed | See-to-click is 17x (Default) or 26x (Fastest) faster than the older computer use. | OpenAI |
| Benchmark | OSWorld 2.1: about 2 min per task, before 11 min. No score is published. | OpenAI |
| Cost | 50 credits per minute (Default), 500 (Fastest). Silence also counts. | OpenAI help |
| Commands | The model streams one text command per line. Each line can run when it arrives. | Third-party teardown |
| Control | Esc twice stops it. A mouse move or key press can pause it. New instructions are accepted during a task. | OpenAI help |
| Not published | Tokens per task, response time in ms, frame rate, motion values. | |

Sources: https://openai.com/index/meet-skydive/ and
https://help.openai.com/en/articles/20001745-using-skydive-on-mac-and-windows

There is no public Skydive API. The nearest public route is `gpt-6.1-terra` on the Responses API over WebSocket.

## Requirements

1. At the default approval level, no pay, send or delete action runs without a question. This includes keys, x,y clicks and Indonesian names. A payment always asks, also in Autonomous mode.
2. Stop works within 0.5 s, also during a long job.
3. The pill morph has no sideways movement and holds 60 fps.
4. Each action runs when its call is complete in the stream.
5. Input tokens for a 10-step task fall by 40 percent. With ChatGPT sign-in they stay below 25,000.
6. Each error that the user sees has a code, a message and a next step.
7. Speed and tokens are measured before and after. A change that lowers the pass rate is removed.

## Decisions

| Decision | Reason |
|---|---|
| Keep structured tool calls | Execution at arrival gives most of the gain with less risk than a new text format. |
| Fixed native window, animated pill inside it | A native resize in each frame causes the shake. |
| Error codes `GL-<GROUP>-<NNN>` | Logic must not compare message text. |
| No CUDA files in the first release | The NVIDIA terms add conditions. |
| Fix the Codex sign-in now, move to the OpenAI open-source sign-in later | The current method has no clear permission for third-party apps. |
| No Skydive or OpenAI name, icon, text or teardown code in Glint | Brand rules and copyright. |
