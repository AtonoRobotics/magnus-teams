# Auto reasoning is chosen per request

2026-12-02. The composer's reasoning picker offers Auto, Off, Low, Medium and High. Auto sent no level, so every request ran at the provider's default (low for gpt-6.2-sol on the codex adapter), a greeting and a long multi-step job alike. The owner: "Auto should truly be auto as that is why it exists at all."

## The choice

- A run left on Auto has a level chosen for its request before its first model call, as ChatGPT's Auto routes each message (`run/auto_reasoning.rs`). One short call on the run's own adapter and model, at reasoning low, with a 1024-token allowance and a 15-second timeout, is shown only the request: the parts the person (or a schedule they set up, or someone asking for them) wrote, Magnus's lines in it, and a chat turn's last four earlier lines, each cut to 1200 characters. It answers with one tool, `choose_reasoning {level: low|medium|high}`; the same object written as text counts (`safety::tool_input`). Its system text states what each level costs and suits; the request is data.
- The choice is recorded as a new event kind, `reasoning_chosen {run, level, why}`. The run's state keeps it beside its pinned configuration, which does not change, and every model call of the run carries it. A restarted or resumed run reads it from the log and does not ask again.
- A choice that fails, times out or names no level leaves the run on the provider's default, as before, and is recorded with why; the run never fails over it. The call goes through the one paid call as an optional extra on the run (`Spender::Extra`), recorded as a `reviewer_reply` with purpose `auto_reasoning`, so its cost is on the run and the month like the reviewer's.
- A level the person picked (Off, Low, Medium, High) is used as it is, with no call. A task started from a chat turn keeps the turn's pick; on Auto it has its own chosen, since a task is often heavier than the turn that started it.
- Only a person's request is chosen for: a chat turn, a task or a schedule's run whose request holds words of the person's. A sub-agent carries its parent's level, picked or chosen. Magnus's own runs (a review, a watch poll, an outcome's or open work's turn, an opener) keep the provider's default with no extra call: nobody asked anything in them, and they run often enough that a call each would cost more than it saves.

The picker in the composer stays as it is.

## Also: Claude levels are efforts

The Anthropic adapter sent Low, Medium and High as a fixed thinking budget,
which Claude 4.7 and later reject with a 400. Models from Claude 4.6 on now
get adaptive thinking with the level as `output_config.effort` (Off asks for
`low`, since the newest cannot turn thinking off); older models keep the
budget. Test: `adapter-anthropic` `thinking_is_adaptive_where_the_model_takes_it`.
