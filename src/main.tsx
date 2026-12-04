import ReactDOM from "react-dom/client";
import OverlayApp from "./overlay/OverlayApp";
import SettingsApp from "./settings/SettingsApp";
import PinApp from "./pin/PinApp";
import "./styles.css";

const params = new URLSearchParams(window.location.search);
const root = ReactDOM.createRoot(document.getElementById("root")!);

if (params.get("view") === "settings") {
  root.render(<SettingsApp />);
} else if (params.get("pin")) {
  root.render(<PinApp id={Number(params.get("pin"))} />);
} else {
  root.render(<OverlayApp monitorId={Number(params.get("monitor") ?? 0)} />);
}