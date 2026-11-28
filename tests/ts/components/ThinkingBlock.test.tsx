/**
 * Code in reasoning: inline code stays in its line, a block is one block.
 * The line of what the model is thinking: on the header only while the fold
 * is closed and the model thinks; the open fold is unchanged.
 */

import { describe, it, expect } from 'vitest';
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
