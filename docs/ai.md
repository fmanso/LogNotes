# Dump and sort with a model

`/dump` turns one block into a tree of blocks. LogNotes sends the block to a chat-completions endpoint you name, shows the proposed tree in a sheet, and writes only the lines you keep. Accept writes the tree as ordinary blocks in one undo step, so `Ctrl+Z` puts the original block back.

There is no bundled model and no account. Until you write `lognotes-ai.json`, `/dump` tells you where the file belongs and writes nothing.

## The settings file

LogNotes reads the settings from a JSON file beside the database:

- Linux: `$XDG_DATA_HOME/lognotes/lognotes-ai.json`, or `~/.local/share/lognotes/lognotes-ai.json` when `XDG_DATA_HOME` is unset.
- Windows: `%LOCALAPPDATA%\LogNotes\lognotes-ai.json`, with `%APPDATA%\LogNotes` as the fallback.

The file takes these keys. Only `base_url` and `model` are required.

| Key | Type | Meaning |
| --- | --- | --- |
| `base_url` | string | The endpoint's base, including any version prefix, such as `https://opencode.ai/inference/go/openai/v1`. |
| `endpoint` | string | The path appended to `base_url`. Defaults to `/chat/completions`. |
| `model` | string | The model name the endpoint expects. |
| `api_key` | string | The bearer token. May read an environment variable with `${env:NAME}`. An explicit `headers.Authorization` wins when both are set. |
| `headers` | object | Extra request headers. A header value may read an environment variable with `${env:NAME}`. |
| `session` | object | `{"header": "x-opencode-session", "id": "..."}` keeps one conversation together across calls. |
| `timeout` | number | Seconds to wait for an answer. Defaults to 45. |
| `json` | object | How the endpoint is told the reply must be JSON. See provider quirks. |
| `params` | object | Extra fields merged into the request body. |
| `prompt` | string | Replaces the bundled instructions that tell the model the reply shape. |
| `max_nodes` | number | The most blocks a proposal may keep, from 1 to 200. Defaults to 200. |
| `max_pages` | number | The most page names sent with the block. Defaults to 300. |

## Use opencode-go

```json
{
  "base_url": "https://opencode.ai/inference/go/openai/v1",
  "model": "deepseek-v4.1-flash",
  "api_key": "${env:OPENCODE_API_KEY}",
  "headers": {
    "User-Agent": "lognotes/0.1.0"
  },
  "session": {
    "header": "x-opencode-session",
    "id": "lognotes-desktop"
  }
}
```

LogNotes expands `${env:OPENCODE_API_KEY}` when it loads the file, so the key stays in your environment instead of the file. A missing variable is an error that names the variable.

`User-Agent` is optional. When the file does not set one, LogNotes sends `lognotes/<version>`.

## From Settings

Settings → AI shows the same file and writes it through the same rules, with mode `0600`. The key field is its own control, and the key is never written to the database. An existing `headers.Authorization: Bearer …` moves into `api_key` on the first save. The page shows the file's own text, so an `${env:NAME}` placeholder stays a placeholder and is not replaced by its value.

## Use a local Ollama

```json
{
  "base_url": "http://127.0.0.1:11434/v1",
  "model": "llama3.2",
  "json": {
    "field": "format",
    "value": "json",
    "retry_without": false
  },
  "timeout": 120
}
```

Ollama asks for JSON through `format: "json"`. Its OpenAI-compatible endpoint accepts the same request shape.

## Provider quirks

The default `json` block sends `response_format: {"type": "json_object"}`. If the endpoint answers 400 or 422, LogNotes retries once without that field, because several providers reject a field they do not know. Set `"retry_without": false` to turn the retry off.

Set `"field": null` to send no JSON marker at all:

```json
"json": { "field": null, "retry_without": false }
```

`params` merges extra fields into every request body. `model` and `messages` are written after `params`, so they win:

```json
"params": { "temperature": 0.2, "top_p": 0.9 }
```

`prompt` replaces the bundled instructions. Keep the reply shape the sheet expects, a JSON object or array with `text`, `marker`, `scheduled`, and `children`.

## What leaves the machine

LogNotes sends the model instructions and three pieces of your data:

- The focused block's text, after the `/dump` token is removed.
- Today's date, so the model can resolve "tomorrow" and "next Friday".
- Up to `max_pages` page names, so the model can link a block to a page that already exists.

The request goes only to `base_url`. The rest of the database, the other blocks, the file paths, and the app's settings stay local. There is no telemetry.

LogNotes checks the block before sending. An empty block is refused with "the block is empty; write something to sort first", and a block over 8 KiB is refused with its size. Both sentences appear in the sheet and nothing is sent.

## What you will see when it fails

Each failure keeps the source block where it was and puts a sentence in the sheet:

- No settings file: `no AI settings at <path>; it needs "base_url" and "model"`.
- Refused credentials: `the model refused the credentials (401): <message>`.
- Timeout: `the model did not answer within 45 seconds`, or whatever `timeout` says.
- An unreachable endpoint: `could not reach the model: <detail>`.
- A malformed reply: `the model replied with something unreadable: <detail>`. The reply itself sits under the message with a Copy button, so you can see what the model sent.
- Any other status: `the model returned <status>: <message>`.

Close the sheet, fix the file, and run `/dump` again. The block keeps its text, with the `/dump` token removed, until you press Accept.
