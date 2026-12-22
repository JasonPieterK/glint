# Providers: Glint and Opensky

Opensky source: `reference/opensky/app`. State: 2026-12-22.

## Providers

| Opensky id | Glint id | Default model | Reasoning or speed | Key env (Glint reads) | Key test |
|---|---|---|---|---|---|
| chatgpt | chatgpt | account default | effort low; speed Standard, Priority, Ultrafast | none (sign in) | model is in the account list |
| openai | openai | gpt-6.1-terra | reasoning effort low | OPENAI_API_KEY | GET /models/{model} |
| google | gemini | gemini-4-neon | thinking level low (Gemini 3 and later) | GEMINI_API_KEY | GET /models/{model} |
| openrouter | openrouter | openai/gpt-6.1-terra | effort low for openai/gpt-6*, gemini-3.5-flash, gemini-4-neon | OPENROUTER_API_KEY | GET /key |
| vercel | vercel | openai/gpt-6.1-terra | none | AI_GATEWAY_API_KEY | GET /credits |
| deepseek | deepseek | deepseek-flash | thinking disabled | DEEPSEEK_API_KEY | GET /models |
| trustedrouter | trustedrouter | anthropic/claude-haiku-5.5 | none | TRUSTEDROUTER_API_KEY | one request with max_tokens 1 |
| custom | custom | none | none | GLINT_CUSTOM_API_KEY, OPENSKY_CUSTOM_API_KEY | picture test (red, blue) |
| here | local | qwen3-vl-2b | thinking off, temperature 0 | none | start the server |

Each key variable `X` also reads as `GLINT_X` and `OPENSKY_X`. The order is `X`, `GLINT_X`, `OPENSKY_X`.
A variable wins over a saved key. Settings does not save a key while a variable is active.

## Model list filters

| Provider | Kept models |
|---|---|
| openrouter | image input, tools, not `:batch` |
| trustedrouter | image input, text output, tools, not `:batch` |
| vercel | language type, image input, text output, tools, not batch |
| deepseek | image input |
| openai | no embedding, whisper, tts, dall-e, moderation, transcribe, realtime, image |
| gemini | supports generateContent |
| chatgpt | image input, not hidden |
| custom | no embed, whisper, tts, rerank, moderation, dall-e, speech, guard |

## Custom base URL

- https only. Plain http is allowed for loopback, private and `.local` hosts.
- No credentials, query, fragment or spaces. A trailing `/chat/completions` is removed.
- `https://<name>.openai.azure.com` uses `/openai/v1/chat/completions`.
- A saved key belongs to one address. An env key also needs `GLINT_CUSTOM_BASE_URL` or `OPENSKY_CUSTOM_BASE_URL` (same prefix) with that address.
- The base URL applies only to the custom provider.
- A key saved by an older build has no address. Save it again.

## Key checks

Glint does not save a key that looks like a key for another service. It tests a typed key before it saves it.

## Live voice

| Opensky connection | Glint |
|---|---|
| api (gpt-realtime-2.1) | openai provider |
| gemini (gemini-4-live, gemini-3.8-live) | gemini provider |
| routerlive (OpenRouter, google/gemini-3.8-live) | openrouter provider |
| minicpm (MiniCPM-o 4.5, duplex) | not supported |

With the openrouter provider, live voice always uses `google/gemini-3.8-live`. The key goes to OpenRouter only.
Differences from Opensky on this connection: Glint does not stop a running action when it hears loud audio, and uses the same prompt and tools as the other live connections.

`GLINT_MODEL`, then `OPENSKY_MODEL`, replaces `gpt-realtime-2.1` for OpenAI live voice. It does not change Gemini or OpenRouter.

### MiniCPM duplex

Glint does not support it. A configuration value is not enough:

- Opensky talks only to the restricted MiniCPM server from the MonstarX Studio source tree. You build it from source (Node.js, CMake, a C++ toolchain) and it downloads the model.
- Opensky's `docs/local.md` says the Windows build of that server still needs testing. The tests ran on Apple silicon.
- The replies are text only. They cannot click or type.
- Opensky no longer offers it in setup.

## Local models

Glint ships no model for these. Configure them.

| Opensky | Glint setup |
|---|---|
| ollama | custom, `http://127.0.0.1:11434/v1`, model `qwen3-vl:2b-instruct`, no key |
| studio (MonstarX) | custom, `http://127.0.0.1:8080/v1`, model id of the loaded model, no key |
| here (qwen3-vl-2b) | local, set `llama-server.exe` and the `.gguf` paths |
| minicpm | only as a vision model: local with a MiniCPM `.gguf` and its mmproj file. The live duplex protocol is not supported. |

Opensky blocks Ollama cloud models in its ollama connection, not in its custom connection.
Glint does the same: with the custom provider at a loopback address on port 11434, a model name with a `cloud` tag is refused.
Glint checks the name only. It does not ask Ollama for `remote_host`.
