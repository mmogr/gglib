/**
 * The reasoning controls, and the three answers the GUI can have about
 * whether the effort half applies to a given model.
 *
 * The rule these tests exist to hold: `unknown` is not `no`. gglib reads a
 * template's capabilities from a *running* server, so almost every model in a
 * library answers "never observed" — and a surface that hid the control on
 * that answer would hide it nearly everywhere, which is precisely the
 * unknown-gates mistake ADR 0007 decision 3 forbids the server to make.
 */

import { describe, it, expect, vi } from 'vitest';
import { render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import '@testing-library/jest-dom';

import { SamplingForm } from '../../../src/components/SamplingForm';
import type { FormCapabilities } from '../../../src/components/SamplingForm/SamplingForm';
import type { InferenceFallback, ResolutionState } from '../../../src/components/SamplingForm/fallbackCaption';
import { ReasoningEffortField } from '../../../src/components/SamplingForm/ReasoningEffortField';
import { ReasoningSupport } from '../../../src/inspector/local/ReasoningSupport';
import type { SamplingLayerName, SparseInferenceConfig, TemplateSupport } from '../../../src/types';
import { samplingExplanation } from '../fixtures/explain';
import { resolvedConfig } from '../fixtures/inference';

const UPSTREAM: InferenceFallback = { kind: 'upstream' };

function renderForm(
  capabilities?: FormCapabilities,
  value?: SparseInferenceConfig,
) {
  const onChange = vi.fn();
  render(
    <SamplingForm
      value={value}
      onChange={onChange}
      fallback={UPSTREAM}
      capabilities={capabilities}
    />,
  );
  return onChange;
}

describe('the effort control across the three template states', () => {
  it.each<[string, TemplateSupport]>([
    ['a template that reads it', 'yes'],
    ['a template nobody has observed', 'unknown'],
  ])('is offered for %s', (_case, reasoningEffort) => {
    renderForm({ reasoningEffort });

    expect(screen.getByLabelText('Reasoning Effort')).toBeInTheDocument();
  });

  it('is hidden for a template measured not to read it', () => {
    renderForm({ reasoningEffort: 'no' });

    expect(screen.queryByLabelText('Reasoning Effort')).not.toBeInTheDocument();
  });

  it('says why it is hidden rather than simply vanishing', () => {
    // Tools ▸'s split: unknown shows the checklist, a definite
    // "no" renders something visible. A control that disappears with no
    // explanation reads as a feature gglib does not have.
    renderForm({ reasoningEffort: 'no' });

    expect(screen.getByText(/does not read a reasoning level/i)).toBeInTheDocument();
  });

  it('never describes an unobserved template as one that refuses', () => {
    renderForm({ reasoningEffort: 'unknown' });

    expect(screen.queryByText(/does not read a reasoning level/i)).not.toBeInTheDocument();
    expect(screen.getByLabelText('Reasoning Effort')).toHaveAccessibleDescription(
      /not yet observed/i,
    );
  });

  it('tells a surface with no model that the control is conditional', () => {
    // The global settings form edits a default that will meet models on both
    // sides of the capability, so nothing may be hidden there — the caption
    // carries the condition instead.
    renderForm();

    expect(screen.getByLabelText('Reasoning Effort')).toHaveAccessibleDescription(
      /models whose template declares reasoning effort/i,
    );
  });

  it('defaults to offering the control when no capabilities are passed at all', () => {
    renderForm();

    expect(screen.getByLabelText('Reasoning Effort')).toBeInTheDocument();
  });

  it('offers every rung of the ladder and no "none"', async () => {
    renderForm();

    const options = screen
      .getAllByRole('option')
      .map((option) => (option as HTMLOptionElement).value);

    expect(options).toEqual(['', 'minimal', 'low', 'medium', 'high', 'xhigh', 'max']);
    expect(options).not.toContain('none');
  });

  it('sends the chosen level up as a level, not an index', async () => {
    const onChange = renderForm();

    await userEvent.selectOptions(screen.getByLabelText('Reasoning Effort'), 'xhigh');

    expect(onChange).toHaveBeenCalledWith({ reasoningEffort: 'xhigh' });
  });

  it('clears the field back to sending no key at all', async () => {
    const onChange = renderForm(undefined, { reasoningEffort: 'high' });

    await userEvent.selectOptions(screen.getByLabelText('Reasoning Effort'), '');

    // Not `{ reasoningEffort: undefined }` with the key present — an absent
    // key is what leaves the template's own default in place.
    expect(onChange).toHaveBeenCalledWith({});
  });
});

describe("the effort control and the template's own list", () => {
  /** Qwen3.8's list: the three levels its template renders. */
  const QWEN: FormCapabilities = { reasoningEffort: 'yes', reasoningEffortLevels: ['low', 'medium', 'xhigh'] };

  const offered = () =>
    screen.getAllByRole('option').map((option) => (option as HTMLOptionElement).value);

  it('offers only the levels a known list holds', () => {
    renderForm(QWEN);

    expect(offered()).toEqual(['', 'low', 'medium', 'xhigh']);
    expect(screen.queryByText(/does not list/i)).not.toBeInTheDocument();
  });

  it('offers all six when the list is unknown', () => {
    renderForm({ reasoningEffort: 'yes' });

    expect(offered()).toEqual(['', 'minimal', 'low', 'medium', 'high', 'xhigh', 'max']);
  });

  it('offers no level for a list known to be empty, and keeps the default', () => {
    renderForm({ reasoningEffort: 'yes', reasoningEffortLevels: [] });

    expect(offered()).toEqual(['']);
  });

  it('shows a saved level the list does not hold as the value, with a quiet note', () => {
    const onChange = renderForm(QWEN, { reasoningEffort: 'max' });

    const control = screen.getByLabelText('Reasoning Effort');
    expect(control).toHaveValue('max');
    expect(offered()).toEqual(['', 'low', 'medium', 'xhigh', 'max']);
    expect(control).toHaveAccessibleDescription(/does not list max \(it lists low, medium, xhigh\)/i);
    // Shown, never changed: nothing is sent until a person picks a level.
    expect(onChange).not.toHaveBeenCalled();
  });

  it('notes nothing for a saved level when the list is unknown', () => {
    renderForm({ reasoningEffort: 'unknown' }, { reasoningEffort: 'max' });

    expect(screen.getByLabelText('Reasoning Effort')).toHaveValue('max');
    expect(screen.queryByText(/does not list/i)).not.toBeInTheDocument();
  });

  /** Qwen3.8 at b12774: its template also rejects `minimal` and `max`. */
  const QWEN_REJECTING: FormCapabilities = { ...QWEN, reasoningEffortRejected: ['minimal', 'max'] };

  it('says a saved level the template rejects is refused by the engine, and keeps it', () => {
    const onChange = renderForm(QWEN_REJECTING, { reasoningEffort: 'max' });

    const control = screen.getByLabelText('Reasoning Effort');
    expect(control).toHaveValue('max');
    expect(control).toHaveAccessibleDescription(/rejects max \(it lists low, medium, xhigh\)\. The engine refuses requests with it\./i);
    expect(control).not.toHaveAccessibleDescription(/still sent/i);
    expect(onChange).not.toHaveBeenCalled();
  });

  it('names no list when only the rejected list is known', () => {
    renderForm({ reasoningEffort: 'yes', reasoningEffortRejected: ['minimal', 'max'] }, { reasoningEffort: 'max' });

    const control = screen.getByLabelText('Reasoning Effort');
    expect(control).toHaveAccessibleDescription(/This model's template rejects max\. The engine refuses requests with it\./);
    expect(control).not.toHaveAccessibleDescription(/it lists/i);
  });

  it('keeps the unlisted note for a saved level the template only leaves out', () => {
    renderForm(QWEN_REJECTING, { reasoningEffort: 'high' });

    const control = screen.getByLabelText('Reasoning Effort');
    expect(control).toHaveAccessibleDescription(/does not list high \(it lists low, medium, xhigh\)\. The level is kept and still sent\./i);
    expect(control).not.toHaveAccessibleDescription(/refuses/i);
  });
});

describe('the effort level in effect below the layer a form edits', () => {
  /** A model whose global settings name `high`, as its explanation reports it. */
  const below = (ownLayer: SamplingLayerName, layer: SamplingLayerName = 'global'): InferenceFallback => ({
    kind: 'resolved',
    ownLayer,
    resolution: {
      explanation: samplingExplanation({
        resolved: resolvedConfig({ reasoningEffort: 'high' }),
        sources: [{ param: 'reasoningEffort', kind: 'layer', layer, label: 'global settings' }],
      }),
      isLoading: false,
      hasError: false,
    },
  });

  it('names the level on the blank option and says where it comes from, without setting it', () => {
    const onChange = vi.fn();
    render(<SamplingForm value={{}} onChange={onChange} fallback={below('request')} capabilities={{ reasoningEffort: 'unknown' }} />);

    const control = screen.getByLabelText('Reasoning Effort');
    expect(control).toHaveValue('');
    expect(control).toHaveDisplayValue('high (inherited)');
    expect(control).toHaveAccessibleDescription(/^Resolves to high — global settings/);
    // An unknown list notes nothing.
    expect(screen.queryByText(/does not list/i)).not.toBeInTheDocument();
    expect(onChange).not.toHaveBeenCalled();
  });

  it('notes an inherited level a known list leaves out, and offers it no option of its own', () => {
    render(
      <SamplingForm
        value={{}}
        onChange={vi.fn()}
        fallback={below('request')}
        capabilities={{ reasoningEffort: 'yes', reasoningEffortLevels: ['low', 'medium', 'xhigh'] }}
      />,
    );

    const control = screen.getByLabelText('Reasoning Effort');
    expect(screen.getAllByRole('option').map((option) => (option as HTMLOptionElement).value)).toEqual(['', 'low', 'medium', 'xhigh']);
    expect(control).toHaveAccessibleDescription(/does not list high \(it lists low, medium, xhigh\)/i);
  });

  it('says an inherited level the template rejects is refused by the engine', () => {
    render(
      <SamplingForm
        value={{}}
        onChange={vi.fn()}
        fallback={below('request')}
        capabilities={{ reasoningEffort: 'yes', reasoningEffortLevels: ['low', 'medium', 'xhigh'], reasoningEffortRejected: ['high'] }}
      />,
    );

    expect(screen.getByLabelText('Reasoning Effort')).toHaveAccessibleDescription(/rejects high .*The engine refuses requests with it\./i);
  });

  it('drops the caption once this layer names a level of its own', () => {
    render(<SamplingForm value={{ reasoningEffort: 'low' }} onChange={vi.fn()} fallback={below('request')} capabilities={{ reasoningEffort: 'yes' }} />);

    expect(screen.getByLabelText('Reasoning Effort')).toHaveValue('low');
    expect(screen.queryByText(/Resolves to high/)).not.toBeInTheDocument();
  });

  it('names nothing for a level the layer being edited set itself', () => {
    render(<SamplingForm value={{}} onChange={vi.fn()} fallback={below('modelUserSet', 'modelUserSet')} capabilities={{ reasoningEffort: 'yes' }} />);

    expect(screen.getByLabelText('Reasoning Effort')).toHaveDisplayValue("Template's own default (send nothing)");
  });

  it('names the level but captions nothing in the compact form, as its other fields do', async () => {
    render(
      <SamplingForm
        value={{}}
        onChange={vi.fn()}
        fallback={below('modelUserSet')}
        capabilities={{ reasoningEffort: 'yes' }}
        compact={{ keys: ['reasoningEffort'], caption: 'Own values.' }}
      />,
    );
    await userEvent.selectOptions(screen.getByLabelText('Add a value'), 'reasoningEffort');

    expect(screen.getByLabelText('Reasoning Effort')).toHaveDisplayValue('high (inherited)');
    expect(screen.queryByText(/Resolves to/)).not.toBeInTheDocument();
  });

  it.each<[string, Partial<ResolutionState>, RegExp | null]>([
    ['while it is read', { isLoading: true }, null],
    ['when it could not be read', { hasError: true }, /^Resolution unavailable/],
  ])('names no level %s, and never says nothing is sent', (_case, state, described) => {
    const fallback: InferenceFallback = {
      kind: 'resolved',
      ownLayer: 'request',
      resolution: { explanation: null, isLoading: false, hasError: false, ...state },
    };
    render(
      <SamplingForm
        value={{}}
        onChange={vi.fn()}
        fallback={fallback}
        capabilities={{ reasoningEffort: 'yes', reasoningEffortLevels: ['low'] }}
      />,
    );

    const control = screen.getByLabelText('Reasoning Effort');
    expect(control).toHaveDisplayValue('Inherited');
    expect(control).not.toHaveAccessibleDescription(/does not list/);
    if (described) expect(control).toHaveAccessibleDescription(described);
    else expect(control).not.toHaveAccessibleDescription(/Resolution unavailable/);
  });

  it('captions nothing in the compact form when the resolution failed', async () => {
    render(
      <SamplingForm
        value={{}}
        onChange={vi.fn()}
        fallback={{ kind: 'resolved', ownLayer: 'modelUserSet', resolution: { explanation: null, isLoading: false, hasError: true } }}
        capabilities={{ reasoningEffort: 'yes' }}
        compact={{ keys: ['reasoningEffort'], caption: 'Own values.' }}
      />,
    );
    await userEvent.selectOptions(screen.getByLabelText('Add a value'), 'reasoningEffort');

    expect(screen.getByLabelText('Reasoning Effort')).toHaveDisplayValue('Inherited');
    expect(screen.queryByText('Resolution unavailable')).not.toBeInTheDocument();
  });

  it('leaves the two surfaces with no model as they were', () => {
    // The global settings form, and the profile editor, which renders the field alone.
    renderForm(undefined, {});
    render(<ReasoningEffortField id="profile-reasoningEffort" value={undefined} onChange={vi.fn()} disabled={false} />);

    for (const control of screen.getAllByLabelText('Reasoning Effort')) {
      expect(control).toHaveDisplayValue("Template's own default (send nothing)");
      expect(control).toHaveAccessibleDescription('Applies to models whose template declares reasoning effort; others ignore it.');
    }
    expect(screen.queryByText(/Resolves to|does not list/)).not.toBeInTheDocument();
  });
});

describe('the budget control, which no template can veto', () => {
  it.each<TemplateSupport>(['yes', 'no', 'unknown'])(
    'is offered even when template support is %s',
    (reasoningEffort) => {
      renderForm({ reasoningEffort });

      expect(screen.getByLabelText('Reasoning Budget')).toBeInTheDocument();
    },
  );

  it('accepts the two values that are not counts', () => {
    // -1 defers to the launch default and 0 stops thinking; a field whose
    // floor was 0 or 1 would refuse one of them.
    renderForm();

    expect(screen.getByLabelText('Reasoning Budget')).toHaveAttribute('min', '-1');
  });

  it('states what an empty field falls through to', () => {
    renderForm();

    expect(screen.getByLabelText('Reasoning Budget')).toHaveAccessibleDescription(
      /launch-time budget applies/i,
    );
  });
});

describe('the model inspector fact line', () => {
  const renderSupport = (support: TemplateSupport | undefined, isRunning: boolean) => {
    const onRecheck = vi.fn();
    render(<ReasoningSupport support={support} isRunning={isRunning} onRecheck={onRecheck} isRechecking={false} />);
    return { onRecheck };
  };

  it.each<[TemplateSupport | undefined, RegExp]>([
    ['yes', /reads reasoning effort/i],
    ['no', /does not read reasoning effort/i],
    ['unknown', /not yet observed/i],
    [undefined, /not yet observed/i],
  ])('states %s as itself', (support, pattern) => {
    renderSupport(support, false);

    expect(screen.getByText(pattern)).toBeInTheDocument();
  });

  it('offers a re-measurement, never an override', async () => {
    // There is no "yes it does really" checkbox here on purpose: the answer
    // comes from the renderer executing the template, and a stored opinion
    // that outranked it would be the defect this arc undoes.
    const { onRecheck } = renderSupport('no', true);

    expect(screen.queryByRole('checkbox')).not.toBeInTheDocument();
    await userEvent.click(screen.getByRole('button', { name: /re-check/i }));
    expect(onRecheck).toHaveBeenCalled();
  });

  it('says it is known after the first load when there is nothing running to read', () => {
    renderSupport('unknown', false);

    expect(screen.getByText(/known after its first load/i)).toBeInTheDocument();
    expect(screen.queryByRole('button')).not.toBeInTheDocument();
  });
});
