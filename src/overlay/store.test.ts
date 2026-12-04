import { beforeEach, describe, expect, it } from "vitest";
import { useOverlay } from "./store";
import type { MonitorCapture } from "../ipc";

const capture: MonitorCapture = {
  id: 0,
  x: 0,
  y: 0,
  width: 1920,
  height: 1080,
  scaleFactor: 1.5,
  imageUrl: "http://snip.localhost/0123456789abcdef/0",
};

beforeEach(() => {
  useOverlay.setState({
    phase: "loading",
    capture: null,
    windows: [],
    selection: null,
    hoverWindow: null,
    tool: null,
    annotations: [],
    preview: null,
    textDraft: null,
    toast: null,
  });
});

describe("选区状态机", () => {
  it("init 进入 selecting", () => {
    useOverlay.getState().init(capture, []);
    expect(useOverlay.getState().phase).toBe("selecting");
  });
  it("窗口单击选中进入 selected 并清空工具", () => {
    useOverlay.getState().init(capture, []);
    useOverlay.getState().setTool("rect");
    useOverlay.getState().selectWindow({ x: 10, y: 10, w: 100, h: 80 });
    const s = useOverlay.getState();
    expect(s.phase).toBe("selected");
    expect(s.tool).toBeNull();
    expect(s.selection).toEqual({ x: 10, y: 10, w: 100, h: 80 });
  });
  it("重新框选清空旧标注", () => {
    useOverlay.getState().init(capture, []);
    useOverlay.getState().selectWindow({ x: 0, y: 0, w: 50, h: 50 });
    useOverlay.getState().setPreview({ kind: "pen", points: [{ x: 1, y: 1 }], color: "#f00", width: 4 });
    useOverlay.getState().commitPreview();
    useOverlay.getState().resetSelection();
    const s = useOverlay.getState();
    expect(s.phase).toBe("selecting");
    expect(s.selection).toBeNull();
    expect(s.annotations).toHaveLength(0);
  });
});

describe("撤销栈", () => {
  it("提交预览入栈，undo 逐个回退", () => {
    useOverlay.getState().init(capture, []);
    const a1 = { kind: "pen" as const, points: [{ x: 0, y: 0 }], color: "#f00", width: 4 };
    const a2 = { kind: "rect" as const, from: { x: 0, y: 0 }, to: { x: 9, y: 9 }, color: "#0f0", width: 2 };
    useOverlay.getState().setPreview(a1);
    useOverlay.getState().commitPreview();
    useOverlay.getState().setPreview(a2);
    useOverlay.getState().commitPreview();
    expect(useOverlay.getState().annotations).toEqual([a1, a2]);
    useOverlay.getState().undo();
    expect(useOverlay.getState().annotations).toEqual([a1]);
    useOverlay.getState().undo();
    expect(useOverlay.getState().annotations).toHaveLength(0);
    useOverlay.getState().undo();
    expect(useOverlay.getState().annotations).toHaveLength(0);
  });
  it("文字输入中 undo 不生效", () => {
    useOverlay.getState().init(capture, []);
    useOverlay.getState().setPreview({ kind: "pen", points: [{ x: 0, y: 0 }], color: "#f00", width: 4 });
    useOverlay.getState().commitPreview();
    useOverlay.getState().openText({ x: 5, y: 5 });
    useOverlay.getState().undo();
    expect(useOverlay.getState().annotations).toHaveLength(1);
  });
});

describe("文字标注", () => {
  it("提交时字号乘 scaleFactor 并去除尾部空白", () => {
    useOverlay.getState().init(capture, []);
    useOverlay.getState().openText({ x: 20, y: 30 });
    useOverlay.getState().updateText("你好\n世界  \n");
    useOverlay.getState().commitText();
    const s = useOverlay.getState();
    expect(s.textDraft).toBeNull();
    expect(s.annotations).toHaveLength(1);
    const a = s.annotations[0];
    expect(a.kind).toBe("text");
    if (a.kind === "text") {
      expect(a.text).toBe("你好\n世界");
      expect(a.fontSize).toBe(18 * 1.5);
      expect(a.pos).toEqual({ x: 20, y: 30 });
    }
  });
  it("空白内容不产生标注", () => {
    useOverlay.getState().init(capture, []);
    useOverlay.getState().openText({ x: 0, y: 0 });
    useOverlay.getState().updateText("   ");
    useOverlay.getState().commitText();
    expect(useOverlay.getState().annotations).toHaveLength(0);
    expect(useOverlay.getState().textDraft).toBeNull();
  });
  it("cancelText 丢弃草稿", () => {
    useOverlay.getState().init(capture, []);
    useOverlay.getState().openText({ x: 0, y: 0 });
    useOverlay.getState().updateText("abc");
    useOverlay.getState().cancelText();
    expect(useOverlay.getState().annotations).toHaveLength(0);
    expect(useOverlay.getState().textDraft).toBeNull();
  });
});