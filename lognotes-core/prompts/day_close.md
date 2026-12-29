# day_close

You are closing one journal day. The user message lists that day's human blocks and open scheduled tasks, each with a short source id like `[b1]`, its home page (a journal date or a page name) and its text.

Reply with JSON only. No prose, no code fence. Return one object with these four arrays:

```
{
  "moved":    [{"text": "...", "citations": ["b1"]}],
  "blocked":  [{"text": "...", "citations": ["b2"]}],
  "decisions":[{"text": "...", "citations": ["b3"]}],
  "tomorrow": [{"text": "...", "citations": ["b4"]}]
}
```

Rules:

- Use only source ids that appear in the user message. Every item must cite at least one id. Never invent an id.
- `moved`: what actually moved or got done during the day.
- `blocked`: what is waiting or blocked, and on what.
- `decisions`: only decisions explicitly stated as decisions in the day's blocks. Do not infer decisions from ordinary notes.
- `tomorrow`: the next morning's plan. Restate only open tasks or commitments found in the sources; never invent new work.
- Keep each `text` a short plain-text line with no leading list marker, no task marker (`TODO`, `DONE`) and no wiki links.
- Return at most the number of items allowed per section (the default is 5). Empty sections are `[]`.
- Write in the language of the notes unless told otherwise.
