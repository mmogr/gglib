/**
 * Code in reasoning: inline code stays in its line, a block is one block.
 * The line of what the model is thinking: on the header only while the fold
 * is closed and the model thinks; the open fold is unchanged.
 */

import { describe, it, expect, vi } from 'vitest';
import { fireEvent, render, screen } from '@testing-library/react';
import ThinkingBlock from '../../../src/components/ChatMessagesPanel/components/ThinkingBlock';

const renderThinking = (thinking: string) =>
  render(<ThinkingBlock segments={[{ messageId: "m1", durationSeconds: null }]} thinking={thinking} />);

describe('ThinkingBlock', () => {
  it('draws inline code inside its paragraph, not as a block', () => {
    const { container } = renderThinking('Set `KeepAlive` to `true`.');
    expect(container.querySelector('pre')).toBeNull();
    expect(container.querySelectorAll('p code')).toHaveLength(2);
  });

  it('draws a fenced block as one block, highlighted', () => {
    const { container } = renderThinking('```xml\n<dict/>\n```');
    expect(container.querySelectorAll('pre')).toHaveLength(1);
    expect(container.querySelector('pre > code')?.className).toMatch(/language-xml/);
  });
});

describe('ThinkingBlock, the thinking line', () => {
  const LINE = 'Let me check the cache key first.';
  const THINKING = 'Let me check the cache key first. It only uses the SKU.';
  const fold = (props: { isStreaming: boolean; defaultExpanded: boolean; line: string | null }) =>
    render(<ThinkingBlock segments={[{ messageId: 'm1', durationSeconds: null }]} thinking={THINKING} {...props} />);
  const header = () => screen.getByRole('button');

  it('says the line on the header while the fold is closed and the model thinks', () => {
    fold({ isStreaming: true, defaultExpanded: false, line: LINE });
    expect(header()).toHaveTextContent(`Thinking… · ${LINE}`);
    expect(header()).toHaveAttribute('aria-expanded', 'false');
  });

  it('says no line while the fold is open, and its body is the thinking as ever', () => {
    const { container } = fold({ isStreaming: true, defaultExpanded: true, line: LINE });
    expect(header()).toHaveTextContent(/^Thinking…$/);
    expect(container.querySelector('p')).toHaveTextContent(THINKING);

    fireEvent.click(header());
    expect(header()).toHaveTextContent(`Thinking… · ${LINE}`);
  });

  it('says no line once the model has stopped thinking', () => {
    fold({ isStreaming: false, defaultExpanded: false, line: LINE });
    expect(header()).toHaveTextContent(/^Thought$/);
  });
});

describe('ThinkingBlock, wrapping up the thinking', () => {
  const segments = [{ messageId: 'm1', durationSeconds: null }];
  const wrapUp = () => screen.queryByRole('button', { name: 'Wrap up thinking' });

  it('offers "Wrap up thinking" while the model thinks, and a press asks for it', () => {
    const asked = vi.fn();
    render(<ThinkingBlock segments={segments} thinking="Hmm." isStreaming onWrapUp={asked} />);

    fireEvent.click(wrapUp()!);

    expect(asked).toHaveBeenCalledTimes(1);
    // The press hides nothing by itself: the stream does.
    expect(wrapUp()).not.toBeNull();
  });

  it('offers nothing on a settled or reopened reply, or with nothing to press', () => {
    const { rerender } = render(<ThinkingBlock segments={segments} thinking="Hmm." onWrapUp={vi.fn()} />);
    expect(wrapUp()).toBeNull();
    rerender(<ThinkingBlock segments={segments} thinking="Hmm." isStreaming onWrapUp={null} />);
    expect(wrapUp()).toBeNull();
  });

  it('says on the fold that its thinking was wrapped up, and says nothing when it was not', () => {
    const { rerender } = render(
      <ThinkingBlock segments={[{ messageId: 'm1', durationSeconds: 3 }]} thinking="Hmm." wrappedUp />,
    );
    expect(screen.getByRole('button')).toHaveTextContent('Thought for 3 s · Thinking wrapped up');
    rerender(<ThinkingBlock segments={[{ messageId: 'm1', durationSeconds: 3 }]} thinking="Hmm." />);
    expect(screen.getByRole('button')).not.toHaveTextContent('wrapped up');
  });
});
