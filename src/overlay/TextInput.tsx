import { useEffect, useRef } from "react";
import { useOverlay } from "./store";

/** 文字标注浮动输入框：Enter 换行，Ctrl+Enter 或点击外部提交，Esc 取消。 */
export default function TextInput() {
  const draft = useOverlay((s) => s.textDraft);
  const color = useOverlay((s) => s.color);
  const fontSize = useOverlay((s) => s.fontSize);
  const capture = useOverlay((s) => s.capture);
  const ref = useRef<HTMLTextAreaElement>(null);

  useEffect(() => {
    if (draft) ref.current?.focus();
  }, [draft?.pos.x, draft?.pos.y]);

  if (!draft || !capture) return null;
  const scale = capture.scaleFactor;
  const { updateText, commitText, cancelText } = useOverlay.getState();

  return (
    <textarea
      ref={ref}
      className="text-input"
      style={{
        left: draft.pos.x / scale,
        top: draft.pos.y / scale,
        color,
        fontSize,
        lineHeight: 1.3,
      }}
      value={draft.value}
      placeholder="输入文字"
      onChange={(e) => updateText(e.target.value)}
      onPointerDown={(e) => e.stopPropagation()}
      onDoubleClick={(e) => e.stopPropagation()}
      onKeyDown={(e) => {
        e.stopPropagation();
        if (e.key === "Escape") {
          cancelText();
        } else if (e.key === "Enter" && (e.ctrlKey || e.metaKey)) {
          commitText();
        }
      }}
      onBlur={() => commitText()}
    />
  );
}