import ReactDOM from "react-dom/client";
import OverlayApp from "./overlay/OverlayApp";
import SettingsApp from "./settings/SettingsApp";
import "./styles.css";

const params = new URLSearchParams(window.location.search);
const root = ReactDOM.createRoot(document.getElementById("root")!);

if (params.get("view") === "settings") {
  root.render(<SettingsApp />);
} else {
  root.render(<OverlayApp monitorId={Number(params.get("monitor") ?? 0)} />);
}