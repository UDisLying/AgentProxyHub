import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { applyAppearanceToDocument, loadAppearance } from "./app/appearance";
import App from "./app/App";
import "./shared/styles/tokens.css";
import "./shared/styles/styles.css";

applyAppearanceToDocument(loadAppearance());

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <App />
  </StrictMode>,
);
