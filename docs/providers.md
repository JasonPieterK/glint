# Providers

State: 2026-12-22.

## Providers

| Service | Glint id | Default model | Reasoning or speed | Key env (Glint reads) | Key test |
|---|---|---|---|---|---|
| chatgpt | chatgpt | account default | effort medium; speed Standard, Priority, Ultrafast | none (sign in) | model is in the account list |
| openai | openai | gpt-6.1-terra | reasoning effort low; speed Standard or Fast (double price) | OPENAI_API_KEY | GET /models/{model} |
| google | gemini | gemini-4-neon | thinking level low (Gemini 3 and later) | GEMINI_API_KEY | GET /models/{model} |
| openrouter | openrouter | openai/gpt-6.1-terra | effort low for openai/gpt-6*, gemini-3.5-flash, gemini-4-neon | OPENROUTER_API_KEY | GET /key |
| vercel | vercel | openai/gpt-6.1-terra | none | AI_GATEWAY_API_KEY | GET /credits |
| deepseek | deepseek | deepseek-flash | thinking disabled | DEEPSEEK_API_KEY | GET /models |
| trustedrouter | trustedrouter | anthropic/claude-haiku-5.5 | none | TRUSTEDROUTER_API_KEY | one request with max_tokens 1 |
| custom | custom | none | none | GLINT_CUSTOM_API_KEY | picture test (red, blue) |
| on this PC | local | qwen3-vl-2b | thinking off, temperature 0; Ollama also gets a closed thinking block | none | start the server |

Each key variable `X` except the custom one also reads as `GLINT_X`. The order is `X`, `GLINT_X`.
A variable wins over a saved key. Settings does not save a key while a variable is active.

Glint opens the connection to the provider when the user presses the hotkey, so the first step starts sooner.
It sends its fixed instructions and the names of saved secrets then, but no task and no screen, and it does not connect before the user agrees to the data page.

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
- A saved key belongs to one address. An env key also needs `GLINT_CUSTOM_BASE_URL` with that address.
- The base URL applies only to the custom provider.
- A key saved by an older build has no address. Save it again.

## Key checks

Glint does not save a key that looks like a key for another service. It tests a typed key before it saves it.

## Live voice

| Live model | Glint |
|---|---|
| OpenAI (gpt-realtime-2.1) | openai provider |
| Google (gemini-4-live, gemini-3.8-live) | gemini provider |
| OpenRouter (google/gemini-3.8-live) | openrouter provider |
| MiniCPM-o 4.5 duplex | not supported |

With the openrouter provider, live voice always uses `google/gemini-3.8-live`. The key goes to OpenRouter only.
On this connection Glint does not stop a running action when it hears loud audio. It uses the same prompt and tools as the other live connections.

`GLINT_MODEL` replaces `gpt-realtime-2.1` for OpenAI live voice. It does not change Gemini or OpenRouter.

## Local models

Glint ships no model for these. Configure them.

| Server | Glint setup |
|---|---|
| ollama | custom, `http://127.0.0.1:11434/v1`, model `qwen3-vl:2b-instruct`, no key |
| MonstarX Studio | custom, `http://127.0.0.1:8080/v1`, model id of the loaded model, no key |
| qwen3-vl-2b on this PC | local, set `llama-server.exe` and the `.gguf` paths |
| MiniCPM | only as a vision model: local with a MiniCPM `.gguf` and its mmproj file. The live duplex protocol is not supported. |

With the custom provider at a loopback address on port 11434, a model name with a `cloud` tag is refused.
Glint checks the name only. It does not ask Ollama for `remote_host`.
