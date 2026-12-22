# Model names and protocol checks

Checked on 2026-12-21 against vendor docs. No API key was used.

## Default model ids

| Default | Result | Source |
|---|---|---|
| `gpt-6.1-terra` (OpenAI) | Listed | OpenAI models page (flagship list) |
| `gpt-realtime-2.1` | Listed | OpenAI models page (voice list) |
| `gemini-4-neon` | Listed | Google AI Studio models page |
| `gemini-4-live` | Listed (Live API, WebSocket only) | Google AI Studio models page |
| `deepseek-flash` | Listed | DeepSeek pricing page |
| `openai/gpt-6.1-terra` (OpenRouter, Vercel) | Not checked. Vendor prefix plus the OpenAI id above | none |
| `anthropic/claude-haiku-5.5` (TrustedRouter) | Could not verify. OpenRouter docs do not list it; TrustedRouter docs not read | none |
| `qwen3-vl-2b` (local) | Display label only. llama-server names the model by its file path or `--alias` | llama.cpp server README |

Ids can still vanish. `ProviderRegistry::resolve_model` reads the live catalog and swaps in the closest id, with `substituted: true`.

## Catalog endpoints used by `list_models`

- OpenAI, DeepSeek, Vercel, TrustedRouter, OpenRouter, custom: `GET {base}/models`, filters ported from `app/providers.js`, `vercel.js`, `openrouter.js`, `trustedrouter.js`, `deepseek.js`.
- Gemini: `GET {base}/models?pageSize=1000` with the `x-goog-api-key` header, follows `nextPageToken`. Keeps models with `generateContent`.
- ChatGPT: Codex `model/list` (needs a signed-in Codex).
- Local: the configured model; `LocalServer::loaded_model` reads `GET /v1/models` from the running server.
- Not confirmed from docs: OpenRouter `architecture.input_modalities` in the response (the JS app relies on it).
- OpenAI `/models` gives no capability data, so non-chat ids (embedding, whisper, tts, realtime, image) are dropped by name.

## llama-server

- No `vendor\llama\llama-server.exe` exists, so nothing was run. Read from the llama.cpp server README.
- Confirmed flags: `--host`, `--port`, `--api-prefix`, `--model`, `--mmproj`, `--ctx-size`, `--parallel`, `--offline`, `--no-webui`, `--jinja`.
- Confirmed: `GET /health` is public, answers 503 while loading and 200 `{"status":"ok"}` when ready. `/v1/health` also works.
- Not confirmed by docs: whether `/health` also lives under `--api-prefix`. The code tries `/{prefix}/health`, `/{prefix}/v1/health`, then `/health`.
- `--no-webui` is listed in the README as the alias of `--no-ui`. Still unproven on the real binary.

## Codex app-server

- `codex` is not installed here, so `generate-json-schema` was not run. Aligned from the published schema files in `openai/codex` (`app-server-protocol/schema/json`) and the CLI source.
- Confirmed: `app-server --stdio` (alias of `--listen stdio://`), `generate-json-schema --out DIR`.
- Confirmed: `item/tool/call` params `threadId, turnId, callId, tool, arguments`. Reply `{success, contentItems:[inputText|inputImage|inputAudio]}` or `{success:false, errorMessage}`.
- Confirmed: `account/login/start` with `type: "chatgpt"`; `account/login/completed` matched by `loginId` with `success`.
- Confirmed: `turn/start` takes `input`, `effort`, `serviceTierForTurn`; input items `text`, `image` (`url`), `audio` (`url`).
- Confirmed: `model/list` items have `model, hidden, isDefault, inputModalities, serviceTiers[{id,name,description}]`.
- Not confirmed: the exact response field names of `account/login/start` (`authUrl`, `loginId`) and `thread/start` (`thread.id`), `turn/start` (`turn.id`). They match the old JS app, which worked against Codex 0.178.
- The Codex installer pins release 0.178.0 and its SHA-512 digests, copied from `app/connector.js`.

## OpenAI Responses

- `/v1/responses` with `store:false`, `include:["reasoning.encrypted_content"]`, `parallel_tool_calls:false`, function tools. Event names (`response.output_text.delta`, `response.completed`, `response.failed`, `response.incomplete`, `error`) come from the JS app. The docs page did not render them. `include` with `store:false` is from OpenAI's documented reasoning flow, not re-read today.

## Gemini Live key

- Docs describe only `?key=` for API keys (and `access_token` for ephemeral tokens). No header form is documented, and a forum report says a header made the socket close. The key stays in the URL. Errors are replaced with fixed text so the URL never prints.
