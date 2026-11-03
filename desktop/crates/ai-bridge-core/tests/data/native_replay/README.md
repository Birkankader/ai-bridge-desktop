# Replayed provider traffic

**These files are written from the provider's documentation, not recorded.** No live call was made to produce them. They show what the documentation of GLM-5.3-Flash (Z.ai's OpenAI-compatible chat completions, <https://docs.z.ai/api-reference/llm/chat-completion>, read 2026-11-02) says it sends. A real capture may differ in ways the documentation does not state, such as field order, extra fields, or how often frames arrive.

`native::integration_tests::replay_tests` serves them over a loopback gateway, byte for byte, split in chunks the test chooses: all at once, in fixed sizes, every byte alone, and between the CR and the LF of each line (that split serves the file with its line ends turned into CRLF).

| File | Status | What it shows |
|------|--------|------|
| `reasoning_then_text.sse` | 200 | `delta.reasoning_content`, then `delta.content`, with multi-byte text |
| `parallel_tool_calls.sse` | 200 | Two tool calls whose pieces arrive in turns, told apart by `index` |
| `tool_stream_arguments.sse` | 200 | With `tool_stream`: the name once, then the arguments in small pieces |
| `usage_with_cached_tokens.sse` | 200 | `usage` in the last frame, with `prompt_tokens_details.cached_tokens` |
| `sensitive.sse` | 200 | `finish_reason: sensitive` after some text |
| `model_context_window_exceeded.sse` | 200 | `finish_reason: model_context_window_exceeded` |
| `network_error.sse` | 200 | `finish_reason: network_error` after some text |
| `read_big_file.sse`, `plain_answer.sse` | 200 | The turns around the failures above |
| `balance_429.json` | 429 | Error code 1113, the documented text for a used-up balance |
| `prompt_too_long_1261.json` | 400 | Error code 1261, "Prompt too long". The status and body layout are assumed: the code comes from the gateway's error list, and the chat completion reference does not list it |

These files are LF, and `.gitattributes` keeps them LF, because the bytes are the test.

## Recording a real one

`native::live_eval_tests::record_provider_fixture` is ignored and only runs by hand. It writes the raw body of one streamed reply and a small `<name>.meta.json` beside it (status, content type, model, when). The `Authorization` header is never written, and the write fails if the key appears in what would be written, as it is or in base64.

```text
NATIVE_EVAL_ENDPOINT=... NATIVE_EVAL_MODEL=... NATIVE_EVAL_API_KEY=... NATIVE_EVAL_RECORD_OUT=<folder> NATIVE_EVAL_RECORD_NAME=<name> \
  bash ./scripts/build.sh desktop-test native::live_eval_tests::record_provider_fixture -- --ignored --nocapture
```

Set `NATIVE_EVAL_RECORD_PROMPT` to change what is asked. A recorded fixture should say so in the table above; read it before committing it, because a reply can hold anything the prompt led to.
