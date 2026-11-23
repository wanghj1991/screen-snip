//! 覆盖窗口状态（zustand）。选区/标注坐标均为画布本地物理像素。

import { create } from "zustand";
import type { MonitorCapture } from "../ipc";
import { type Annotation, type Tool, COLORS, LINE_WIDTHS, BRUSH_SIZES, FONT_SIZES } from "./annotations";
import type { Pt, Rect } from "./geometry";

export type Phase = "loading" | "selecting" | "selected";

export interface TextDraft {
  pos: Pt;
  value: string;
}

interface OverlayState {
  phase: Phase;
  capture: MonitorCapture | null;
  windows: Rect[];
  selection: Rect | null;
  hoverWindow: Rect | null;
  cursor: Pt;
  tool: Tool | null;
  color: string;
  lineWidth: number;
  brushSize: number;
  fontSize: number;
  annotations: Annotation[];
  preview: Annotation | null;
  textDraft: TextDraft | null;
  toast: string | null;

  init: (capture: MonitorCapture, windows: Rect[]) => void;
  reset: () => void;
  setCursor: (p: Pt) => void;
  setHoverWindow: (r: Rect | null) => void;
  setSelection: (r: Rect | null) => void;
  selectWindow: (r: Rect) => void;
  resetSelection: () => void;
  setTool: (t: Tool | null) => void;
  setColor: (c: string) => void;
  setLineWidth: (w: number) => void;
  setBrushSize: (s: number) => void;
  setFontSize: (s: number) => void;
  setPreview: (a: Annotation | null) => void;
  commitPreview: () => void;
  undo: () => void;
  openText: (pos: Pt) => void;
  updateText: (value: string) => void;
  commitText: () => void;
  cancelText: () => void;
  setToast: (msg: string | null) => void;
}

export const useOverlay = create<OverlayState>((set, get) => ({
  phase: "loading",
  capture: null,
  windows: [],
  selection: null,
  hoverWindow: null,
  cursor: { x: 0, y: 0 },
  tool: null,
  color: COLORS[0],
  lineWidth: LINE_WIDTHS[1],
  brushSize: BRUSH_SIZES[1],
  fontSize: FONT_SIZES[1],
  annotations: [],
  preview: null,
  textDraft: null,
  toast: null,

  init: (capture, windows) => set({ capture, windows, phase: "selecting" }),
  reset: () =>
    set({
      phase: "loading",
      capture: null,
      windows: [],
      selection: null,
      hoverWindow: null,
      cursor: { x: 0, y: 0 },
      tool: null,
      annotations: [],
      preview: null,
      textDraft: null,
      toast: null,
    }),
  setCursor: (p) => set({ cursor: p }),
  setHoverWindow: (r) => set({ hoverWindow: r }),
  setSelection: (r) => set({ selection: r }),
  selectWindow: (r) =>
    set({ selection: r, phase: "selected", hoverWindow: null, tool: null }),
  resetSelection: () =>
    set({
      selection: null,
      phase: "selecting",
      annotations: [],
      preview: null,
      tool: null,
      textDraft: null,
    }),
  setTool: (t) => set({ tool: t, preview: null }),
  setColor: (c) => set({ color: c }),
  setLineWidth: (w) => set({ lineWidth: w }),
  setBrushSize: (s) => set({ brushSize: s }),
  setFontSize: (s) => set({ fontSize: s }),
  setPreview: (a) => set({ preview: a }),
  commitPreview: () => {
    const { preview, annotations } = get();
    if (preview) set({ annotations: [...annotations, preview], preview: null });
  },
  undo: () => {
    const { annotations, textDraft } = get();
    if (textDraft) return;
    if (annotations.length > 0) set({ annotations: annotations.slice(0, -1) });
  },
  openText: (pos) => set({ textDraft: { pos, value: "" }, preview: null }),
  updateText: (value) => {
    const draft = get().textDraft;
    if (draft) set({ textDraft: { ...draft, value } });
  },
  commitText: () => {
    const { textDraft, color, fontSize, capture, annotations } = get();
    if (!textDraft || !capture) return;
    const text = textDraft.value.replace(/\s+$/, "");
    if (text.trim().length > 0) {
      const a: Annotation = {
        kind: "text",
        pos: textDraft.pos,
        text,
        color,
        fontSize: fontSize * capture.scaleFactor,
      };
      set({ annotations: [...annotations, a], textDraft: null });
    } else {
      set({ textDraft: null });
    }
  },
  cancelText: () => set({ textDraft: null }),
  setToast: (msg) => set({ toast: msg }),
}));