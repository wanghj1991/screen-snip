import { useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { getConfig, setConfig, pickSaveDir, type AppConfig } from "../ipc";

const CODE_MAP: Record<string, string> = {
  Semicolon: ";",
  Comma: ",",
  Period: ".",
  Slash: "/",
  Backslash: "\\",
  Minus: "-",
  Equal: "=",
  BracketLeft: "[",
  BracketRight: "]",
  Quote: "'",
  Backquote: "`",
};

function keyFromEvent(e: React.KeyboardEvent): string | null {
  const code = e.code;
  if (/^Key[A-Z]$/.test(code)) return code.slice(3);
  if (/^Digit[0-9]$/.test(code)) return code.slice(5);
  if (/^F([1-9]|1[0-2])$/.test(code)) return code;
  if (code === "Space") return "Space";
  if (CODE_MAP[code]) return CODE_MAP[code];
  if (/^Arrow(Up|Down|Left|Right)$/.test(code)) return code;
  return null;
}

function buildHotkey(e: React.KeyboardEvent): string | null {
  const key = keyFromEvent(e);
  if (!key) return null;
  const mods: string[] = [];
  if (e.ctrlKey) mods.push("Ctrl");
  if (e.altKey) mods.push("Alt");
  if (e.shiftKey) mods.push("Shift");
  if (e.metaKey) mods.push("Super");
  const isFKey = /^F([1-9]|1[0-2])$/.test(key);
  if (mods.length === 0 && !isFKey) return null;
  return [...mods, key].join("+");
}

export default function SettingsApp() {
  const [config, setConfigState] = useState<AppConfig | null>(null);
  const [recording, setRecording] = useState(false);
  const [message, setMessage] = useState<{ kind: "ok" | "err"; text: string } | null>(null);

  useEffect(() => {
    void getConfig().then(setConfigState);
    const un = listen<string>("hotkey-failed", (e) => {
      setMessage({ kind: "err", text: e.payload });
    });
    return () => {
      void un.then((f) => f());
    };
  }, []);

  if (!config) return <div className="settings-loading">加载配置…</div>;

  const onSave = async () => {
    try {
      await setConfig(config);
      setMessage({ kind: "ok", text: "设置已保存" });
    } catch (e) {
      setMessage({ kind: "err", text: String(e) });
    }
  };

  return (
    <div className="settings">
      <h2>Screen Snip 设置</h2>
      {message && <div className={`banner ${message.kind}`}>{message.text}</div>}

      <div className="form-row">
        <label>截图热键</label>
        <div
          className={`hotkey-box ${recording ? "recording" : ""}`}
          tabIndex={0}
          onFocus={() => setRecording(true)}
          onBlur={() => setRecording(false)}
          onKeyDown={(e) => {
            e.preventDefault();
            const hotkey = buildHotkey(e);
            if (hotkey) {
              setConfigState({ ...config, hotkey });
              setMessage(null);
            }
          }}
        >
          {recording ? "按下新组合键（如 Alt+A）" : config.hotkey}
        </div>
        <div className="hint">点击后按下组合键；与微信冲突时请更换</div>
      </div>

      <div className="form-row">
        <label>开机自启</label>
        <input
          type="checkbox"
          checked={config.autostart}
          onChange={(e) => setConfigState({ ...config, autostart: e.target.checked })}
        />
      </div>

      <div className="form-row">
        <label>默认保存目录</label>
        <div className="dir-row">
          <input type="text" readOnly value={config.saveDir} />
          <button
            onClick={async () => {
              const dir = await pickSaveDir();
              if (dir) setConfigState({ ...config, saveDir: dir });
            }}
          >
            选择
          </button>
        </div>
      </div>

      <div className="form-actions">
        <button className="primary" onClick={() => void onSave()}>
          保存
        </button>
      </div>
    </div>
  );
}