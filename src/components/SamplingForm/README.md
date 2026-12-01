# SamplingForm

<!-- module-docs:start -->

The sampling form: a tristate inference parameter form where each field can be `undefined` (inherit parent default), `null` (explicitly unset), or a concrete number (override). Shows reset buttons when a field is explicitly set and displays the effective inherited value as a placeholder hint.

## What an empty field inherits

The form renders at three different rungs of the resolution ladder (request → profile → per-model → global settings, with a model's recipe beneath them), so an empty field means something different on each. Beneath the recipe there is no floor (ADR 0022): a field nothing names is not sent, and llama.cpp's own default applies. The required `fallback` prop says which rung this surface edits:

| Surface | `fallback` | An empty field falls through to |
|---|---|---|
| Settings → Global Inference Parameter Defaults | `{ kind: 'upstream' }` | a model's recipe where it has one, llama.cpp's own defaults otherwise — the caption names llama.cpp's number, and a model's own answer shows on the `explain` surface |
| The inspector's Sampling and Reasoning rows (`compact`) | `{ kind: 'resolved', ownLayer: 'modelUserSet' }` | the global setting, or whatever the backend says |
| `inspector/LoadOptionsSheet` | `{ kind: 'resolved', ownLayer: 'request' }` | profile → model → global → the model's recipe, then llama.cpp's defaults |

An unset slider shows no number (—); its caption names what it inherits. On the `resolved` surfaces the caption, placeholder, and slider position all come from `GET /api/models/:id/explain`. Nothing here re-derives the ladder: `resolve_layers_with_sources` computes value and provenance in one pass so that no second implementation can explain a decision the resolution did not take.

`ownLayer` is what lets a caption stay quiet when the value on screen came from the very layer being edited — clearing that field will re-resolve to something the saved explanation cannot yet name.

## The compact form

The inspector's Sampling and Reasoning rows open the form in place with `compact`: only the fields of the row that are set, then "Add a value" listing the rest, and one caption over them (where an empty field's value comes from) in place of a caption per field.

## The one conditional control

Every sampling parameter here reaches the sampler on every model. `reasoning_effort` does not: it is a variable handed to a chat template, and a template that does not read it ignores it in silence. gglib reads which templates those are (ADR 0007). It sends a resolved level either way; on a model whose observed capabilities say `no`, the template ignores it.

So the optional `capabilities` prop carries that answer, and it has **three** states rather than two:

| `capabilities.reasoningEffort` | The effort control |
|---|---|
| `'yes'` | offered, captioned "the template reads it" |
| `'unknown'` | offered, captioned "not yet observed — start the model to check" |
| `'no'` | **hidden**, replaced by a visible sentence saying the template does not read a level |
| prop omitted | offered, captioned with the condition — the global-settings surface, which has no model |

`unknown` is the common answer, not an edge case: capabilities are read from `GET /props` while a model runs, so every model nobody has launched on this installation answers it. Hiding the control there would gate it on nearly the whole library, which is the mistake ADR 0007 decision 3 forbids. Omitting the prop is therefore safe by construction — nothing is ever hidden by default, only captioned differently.

`capabilities.reasoningEffortLevels` is the levels the model's template lists. Present, the select offers only those; absent (unknown, or no model), it offers all six. A saved level the list leaves out stays the select's value with a note that the template does not list it, and is never changed: a level the list leaves out can still work. `capabilities.reasoningEffortRejected` is the levels the template rejects; for a saved or inherited level it holds, the note says the template rejects it and the engine refuses requests with it, and the level is still never changed. Both lists come from the model detail as Rust reads them; the form only reads them.

With the field empty on a `resolved` surface, the level a layer below names is the one in effect: the blank option names it ("max (inherited)") and, outside the compact form, the caption says where it comes from ("Resolves to max — …"), with the same note when the list leaves it out or the template rejects it. The select's value stays blank, so the level is never sent or saved as this layer's own. While the explanation is read, or when it could not be, the blank option reads "Inherited" and names no level, with "Resolution unavailable" under it on a failure as under the other fields. With no level below, or on a surface with no model, it reads "Template's own default (send nothing)".

The **budget** is not gated at all. llama.cpp enforces it sampler-side, so no template can veto it, and the field shows for every model.

## Key Files

| File | Role |
|------|------|
| `SamplingForm.tsx` | Sliders and number inputs for the sampling parameters, plus the reasoning group, with inline reset controls; `compact` draws only the set fields and "Add a value" |
| `ReasoningEffortField.tsx` | The effort select, the three answers about whether it applies, and the levels the model's template lists |
| `fallbackCaption.ts` | What to say (and what number or effort level to show) under an empty field on each surface |
| `SamplingForm.css` | Slider and range input styling |

## Tristate Semantics

| Value | Meaning |
|-------|---------|
| `undefined` | Inherit from server/global default |
| `null` | Explicitly clear (override with "no value") |
| `number` | Explicit numeric override |

<!-- module-docs:end -->
