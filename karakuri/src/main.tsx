import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { ContextMenuProvider, ToastProvider } from "@fuzen/ui/react";
import { ToastOverlay } from "@fuzen/ui/tauri/react";
import "@fuzen/ui/styles.css";
import "./index.css";
import { App } from "./App";
import { prepareApi } from "./api";

const isOverlay = new URLSearchParams(window.location.search).get("window") === "fuzen-toasts";
if (isOverlay) document.documentElement.dataset.overlay = "true";

await prepareApi();
createRoot(document.getElementById("root")!).render(
  <StrictMode>
    {isOverlay ? (
      <ToastOverlay defaultApp={{ id: "karakuri", name: "Karakuri", shortName: "KR" }} />
    ) : (
      <ToastProvider manageTooltips>
        <ContextMenuProvider suppressNativeMenu>
          <App />
        </ContextMenuProvider>
      </ToastProvider>
    )}
  </StrictMode>,
);
