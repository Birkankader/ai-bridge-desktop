# Models from the gateway, thinking depth and request options

## The model list

Settings and the composer's model picker now ask your gateway which models it offers. If the gateway cannot answer or returns nothing, the list offers `GLM-5.3-Flash` and shows the gateway's own words, without your key. A new profile starts on `GLM-5.3-Flash`. You can always type another model, and a saved profile keeps what it has.

The context window follows the same order: the number you typed, then what the gateway reports, then 1,000,000 for `GLM-5.3-Flash`. The row in Settings says where the number came from, and you can change it.

## Thinking depth

Settings › Agents & models has a **Reasoning effort** row, and the model picker has a quick choice: Default, Low, High or Max. It belongs to the profile, so it applies to every chat on that profile. If your gateway refuses a level, choose Default. It applies to the OpenAI-compatible protocol only.

## Advanced request options

- **Request headers** are sent with every request. Headers that carry your key or describe the request, such as `authorization`, `content-type` and `host`, are refused.
- **Extra request body** fields are merged into every request, for example `tool_stream` or `thinking.clear_thinking` on Z.ai. Fields the app owns (`messages`, `tools`, `model`, `stream`) are refused.
- **Replay reasoning** sends the model's earlier thinking with the next request, for gateways that ask for it.

Each object is limited to 16 KiB, and a refusal says why in the row. Header values are not written to chat journals.

## Cache share

The context tag above the composer shows how much of the last request came from the provider's cache. It appears only when the provider reports it.
