import { useEffect, useRef } from 'react';
import type { ThinkingBubble } from '../utils/thinkingBubbles';
import { isBubbleClickDismissible } from '../utils/thinkingBubbles';

function ThinkingBubbleCard({
  bubble,
  onDismiss,
}: {
  bubble: ThinkingBubble;
  onDismiss: (id: string) => void;
}) {
  const cardRef = useRef<HTMLDivElement>(null);
  const lastWheelAt = useRef(Number.NEGATIVE_INFINITY);

  useEffect(() => {
    const card = cardRef.current;
    if (card) card.scrollTop = card.scrollHeight;
  }, [bubble.content]);

  const dismiss = () => {
    const selection = typeof window !== 'undefined' ? window.getSelection() : null;
    const selectionIsInsideBubble = Boolean(
      selection &&
        !selection.isCollapsed &&
        selection.anchorNode &&
        cardRef.current?.contains(selection.anchorNode)
    );
    if (
      isBubbleClickDismissible(
        selectionIsInsideBubble,
        lastWheelAt.current,
        performance.now()
      )
    ) {
      onDismiss(bubble.id);
    }
  };

  return (
    <div
      ref={cardRef}
      role="button"
      tabIndex={0}
      aria-label="Dismiss reasoning bubble"
      onClick={dismiss}
      onKeyDown={(event) => {
        if (event.key === 'Enter' || event.key === ' ') {
          event.preventDefault();
          onDismiss(bubble.id);
        }
      }}
      onWheel={() => {
        lastWheelAt.current = performance.now();
      }}
      className="pointer-events-auto max-h-48 w-[min(360px,calc(100vw-24px))] overflow-y-auto rounded-xl border border-violet-400/30 bg-[#171525]/95 px-3 py-2 text-xs leading-relaxed text-violet-100 shadow-xl backdrop-blur select-text cursor-pointer"
    >
      <div className="mb-1 text-[10px] font-semibold uppercase tracking-wide text-violet-300">
        Thinking
      </div>
      <div className="whitespace-pre-wrap break-words">{bubble.content}</div>
    </div>
  );
}

export function ThinkingBubbleStack({
  bubbles,
  onDismiss,
}: {
  bubbles: ThinkingBubble[];
  onDismiss: (id: string) => void;
}) {
  if (bubbles.length === 0) return null;
  return (
    <div
      aria-label="Live reasoning"
      className="pointer-events-none fixed left-3 top-20 z-40 flex max-h-[calc(100vh-6rem)] flex-col gap-2 overflow-visible"
    >
      {bubbles.map((bubble) => (
        <ThinkingBubbleCard key={bubble.id} bubble={bubble} onDismiss={onDismiss} />
      ))}
    </div>
  );
}
