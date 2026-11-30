/**
 * The `reasoning_effort` control, the three answers a surface can have
 * about whether it applies, and the levels it offers.
 *
 * A model whose template's list is known is offered only the levels on it,
 * and an unknown list offers all six. A saved level the list leaves out stays
 * the control's value, with a note: an unlisted level can still work, so the
 * note says it will fail only when the template's rejected list holds it, and
 * nothing changes it either way.
 *
 * With nothing set on this layer, a level a lower layer names is the one in
 * effect: the blank option names it and a caption says where it comes from,
 * as the other fields' placeholders and captions do, with the same note when
 * the list leaves it out. It stays that layer's: the control's value is still
 * blank, so nothing here sends or saves it as this layer's own. While what
 * lies below is being read, or could not be, the blank option reads
 * "Inherited" and names no level.
 *
 * Split out of `SamplingForm` because it is the only field there
 * that is *conditional on the model*: every sampling parameter reaches the
 * sampler on every model, while an effort level reaches only a chat template
 * that reads the variable. That condition — and the fact that it has three
 * states, not two — is the whole content of this file.
 */

import { FC } from 'react';
import { Info } from 'lucide-react';
import type { TemplateSupport } from '../../types';
import type { ReasoningEffort } from '../../types/generated/ReasoningEffort';
import {
  REASONING_EFFORT_LEVELS,
  offeredLevels,
  type ReasoningEffortLevel,
} from '../../constants/reasoningEffort';
import { Icon } from '../ui/Icon';
import { Select } from '../ui/Select';

const DEFAULT_FIELD_ID = 'inference-param-reasoningEffort';

export interface ReasoningEffortFieldProps {
  /** The level currently set on this layer, or undefined when unset. */
  value: ReasoningEffortLevel | undefined;
  onChange: (level: ReasoningEffortLevel | undefined) => void;
  disabled: boolean;
  /**
   * DOM id for the control, so a second surface can render this without
   * colliding with the global form's. Defaults to the global form's id.
   */
  id?: string;
  /**
   * What this surface knows about the model's template.
   *
   * `undefined` means *this surface has no model* — the global settings
   * form, which edits a default that will meet every model in the library.
   * That is a property of the surface, not an unobserved model, and it gets
   * its own caption rather than borrowing the unobserved one.
   */
  support?: TemplateSupport;
  /**
   * The levels the model's template lists. `undefined` when the list is
   * unknown, and on a surface with no model: every level is offered.
   */
  levels?: readonly ReasoningEffort[];
  /**
   * The levels the model's template rejects, which the engine refuses a
   * request with. `undefined` when unknown, and on a surface with no model.
   */
  rejected?: readonly ReasoningEffort[];
  /**
   * What this layer inherits when it names no level: the level a layer below
   * names, or `null` while that is not known (read, or failed), and its
   * caption (`null` on a surface that captions no field). `undefined` when no
   * layer below names a level, and on a surface with no model.
   */
  inherited?: { level: ReasoningEffort | null; caption: string | null };
}

/** What the blank option reads, given what this layer inherits. */
function blankLabel(inherited: ReasoningEffortFieldProps['inherited']): string {
  if (!inherited) return "Template's own default (send nothing)";
  return inherited.level ? `${inherited.level} (inherited)` : 'Inherited';
}

/**
 * The note under a level the template's list leaves out, or rejects. `listed`
 * is `undefined` when the list is unknown, and then names no levels.
 */
function unlistedNote(value: ReasoningEffort, listed: readonly ReasoningEffortLevel[] | undefined, rejected: boolean): string {
  const lists = listed === undefined ? '' : listed.length > 0 ? ` (it lists ${listed.join(', ')})` : ' (it lists none)';
  if (rejected) return `This model's template rejects ${value}${lists}. The engine refuses requests with it.`;
  return `This model's template does not list ${value}${lists}. The level is kept and still sent.`;
}

/**
 * What to say under the control, per state. Never silent: an effort level that
 * may or may not be read is exactly the case a caption exists for.
 */
function caption(support: TemplateSupport | undefined): string {
  switch (support) {
    case 'yes':
      return "This model's template reads reasoning effort, so a level set here is honoured.";
    case 'unknown':
      // The state most models are in. Worded as a gap in gglib's knowledge,
      // never as a property of the model — the level is still sent.
      return 'Not yet observed — start the model to find out whether its template reads this. A level set here is sent either way.';
    default:
      // No model in scope. Name the condition instead of the model, the same
      // move `fallbackCaption` makes for a value it cannot attribute.
      return 'Applies to models whose template declares reasoning effort; others ignore it.';
  }
}

/**
 * The `no` case: no control, and a sentence saying why.
 *
 * Hiding the control alone would be indistinguishable from the field not
 * existing, which is how a user concludes gglib cannot do this at all. The
 * composer's Tools ▸ is the precedent — unknown shows the checklist,
 * a definite "no" says "This model can't call tools".
 *
 * No state colour: whether a template reads a kwarg is a fact about the model,
 * not a degraded state, and `SamplingProvenanceSection` makes the same call
 * for the same reason.
 */
const UnsupportedNote: FC = () => (
  <div className="flex flex-col gap-[0.4rem]">
    <span className="text-sm font-semibold text-text">Reasoning Effort</span>
    <span className="flex items-start gap-xs text-xs text-text-muted">
      <Icon icon={Info} size={13} className="mt-[2px] shrink-0" />
      <span>
        This model&apos;s template does not read a reasoning level, so there is none to set here.
        The reasoning budget below still applies.
      </span>
    </span>
  </div>
);

export const ReasoningEffortField: FC<ReasoningEffortFieldProps> = ({
  value,
  onChange,
  disabled,
  support,
  levels,
  rejected,
  inherited,
  id = DEFAULT_FIELD_ID,
}) => {
  const captionId = `${id}-description`;
  const inheritedId = `${id}-inherited`;
  const noteId = `${id}-unlisted`;

  // The one state that hides the control. `unknown` deliberately does not:
  // only a measured `no` says the template ignores the level (ADR 0007
  // decision 3), so hiding on `unknown` would gate the control on every model
  // nobody has launched — which is most of them.
  if (support === 'no') return <UnsupportedNote />;

  const offered = offeredLevels(levels);
  // The level in effect: this layer's, else the one a layer below names.
  const inEffect = value ?? inherited?.level ?? undefined;
  // Only a known list can leave a level out. A saved level keeps its option,
  // or the select would read blank for a value it still holds; an inherited
  // one is named on the blank option instead, so it gets none.
  const unlisted = inEffect !== undefined && !offered.includes(inEffect);
  // A level the template rejects is noted as one the engine refuses.
  const refused = inEffect !== undefined && (rejected?.includes(inEffect) ?? false);
  const noted = unlisted || refused;
  const options =
    value !== undefined && unlisted ? REASONING_EFFORT_LEVELS.filter((level) => level === value || offered.includes(level)) : offered;
  const inheritedCaption = value === undefined ? (inherited?.caption ?? null) : null;
  const describedBy = [inheritedCaption !== null && inheritedId, captionId, noted && noteId].filter(Boolean).join(' ');

  return (
    <div className="flex flex-col gap-[0.4rem]">
      <label htmlFor={id} className="text-sm font-semibold text-text">
        Reasoning Effort
      </label>
      <span className="block max-w-[220px]">
        <Select
          id={id}
          size="sm"
          disabled={disabled}
          value={value ?? ''}
          aria-describedby={describedBy}
          onChange={(e) => onChange((e.target.value || undefined) as ReasoningEffortLevel | undefined)}
        >
          {/*
            Blank is not a seventh rung: it names no level on this layer, and
            reads what that leaves. A level a layer below names, by name;
            "Inherited" while what is below is not known; and with nothing
            below, or no model, the template's own default (measured `medium`
            on gpt-oss). gglib offers no `none` level anywhere: it is no
            level, and thinking off is the reasoning budget of 0.
          */}
          <option value="">{blankLabel(inherited)}</option>
          {options.map((level) => (
            <option key={level} value={level}>
              {level}
            </option>
          ))}
        </Select>
      </span>
      {inheritedCaption !== null && (
        <span id={inheritedId} className="text-xs text-text-muted italic">
          {inheritedCaption}
        </span>
      )}
      <span id={captionId} className="text-xs text-text-muted italic">
        {caption(support)}
      </span>
      {noted && (
        <span className="flex items-start gap-xs text-xs text-text-muted">
          <Icon icon={Info} size={13} className="mt-[2px] shrink-0" />
          <span id={noteId}>{unlistedNote(inEffect, levels === undefined ? undefined : offered, refused)}</span>
        </span>
      )}
    </div>
  );
};
