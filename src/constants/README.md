# constants

<!-- module-docs:start -->

Application-wide shared constant values: fixed, non-environment-specific values used across UI components and the runtime layer.

## Key Files

| File | Role |
|------|------|
| `prompts.ts` | `DEFAULT_SYSTEM_PROMPT = 'You are a helpful assistant.'` — default chat system prompt; keeps runtime hooks free of UI-level defaults |
| `settingsDefaults.ts` | Default value and accepted range for each numeric settings-modal field, mirroring `Settings::with_defaults()` and `validate_settings()` in `crates/gglib-core/src/settings.rs` |
| `inferenceDefaults.ts` | Accepted range for each sampling parameter, mirroring `validate_inference_config()`; no fallback value, since there is no floor (ADR 0022) |
| `secrets.ts` | The proxy key's reference for the one reveal, and the command that prints each stored secret in a terminal, mirroring `SettingSecret::reveal_command` (pinned by `tests/ts/contracts/revealCommands.test.ts`) |
| `reasoningEffort.ts` | The six-rung effort ladder, spelled as `ReasoningEffort::as_str` spells it on the wire. No `none` rung exists in gglib: thinking off is the reasoning budget of 0, and a client's `"none"` is read as that budget |

Adding constants here prevents duplication and ensures consistent defaults across tests, the backend API, and the UI.

<!-- module-docs:end -->
