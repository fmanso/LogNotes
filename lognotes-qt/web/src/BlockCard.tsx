import { useSyncExternalStore } from "react";
import { blockStore } from "./blockStore";
import type { Theme } from "./bridge";

type Props = {
  elementId: string;
  blockId: number;
  theme: Theme;
  selected: boolean;
  onOpen: (blockId: number) => void;
  onRelink: (elementId: string) => void;
  onRemove: (elementId: string) => void;
};

function swallow(event: { stopPropagation(): void }): void {
  event.stopPropagation();
}

export function BlockCard({
  elementId,
  blockId,
  theme,
  selected,
  onOpen,
  onRelink,
  onRemove,
}: Props) {
  const blocks = useSyncExternalStore(
    blockStore.subscribe,
    blockStore.getSnapshot,
  );
  const block = blocks[String(blockId)];
  const selectedClass = selected ? " ln-card--selected" : "";

  if (!block || block.missing) {
    return (
      <div
        className={`ln-card ln-card--missing ln-card--${theme}${selectedClass}`}
        data-block-id={blockId}
        data-element-id={elementId}
        title={`Missing block #${blockId}`}
        onPointerDown={swallow}
      >
        <span className="ln-card__missing-tag">Missing block</span>
        <span className="ln-card__missing-id">#{blockId}</span>
        <div className="ln-card__actions">
          <button
            type="button"
            className="ln-card__action ln-card__relink"
            onPointerDown={swallow}
            onClick={(event) => {
              event.stopPropagation();
              onRelink(elementId);
            }}
          >
            Relink
          </button>
          <button
            type="button"
            className="ln-card__action ln-card__remove"
            onPointerDown={swallow}
            onClick={(event) => {
              event.stopPropagation();
              onRemove(elementId);
            }}
          >
            Remove
          </button>
        </div>
      </div>
    );
  }

  const open = (event: { stopPropagation(): void }) => {
    event.stopPropagation();
    onOpen(blockId);
  };

  return (
    <div
      className={`ln-card ln-card--${theme}${selectedClass}`}
      data-block-id={blockId}
      data-element-id={elementId}
      role="button"
      tabIndex={0}
      title={`Open block #${blockId}`}
      onPointerDown={swallow}
      onClick={open}
      onKeyDown={(event) => {
        if (event.key === "Enter" || event.key === " ") {
          event.preventDefault();
          open(event);
        }
      }}
    >
      <div className="ln-card__head">
        {block.marker ? (
          <span className="ln-card__marker">{block.marker}</span>
        ) : null}
        {block.scheduled ? (
          <span className="ln-card__scheduled">{block.scheduled}</span>
        ) : null}
      </div>
      <div
        className="ln-card__body"
        dangerouslySetInnerHTML={{ __html: block.html }}
      />
      {block.diagram ? (
        <img
          className="ln-card__diagram"
          src={block.diagram}
          alt=""
          draggable={false}
          title={block.diagramError || undefined}
        />
      ) : null}
      <div className="ln-card__foot">
        <span className="ln-card__source">
          {block.source || block.date || "No source page"}
        </span>
      </div>
    </div>
  );
}
