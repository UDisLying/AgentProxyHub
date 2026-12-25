import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { applyAppearanceToDocument, loadAppearance } from "./appearance";
import App from "./App";
import "./tokens.css";
import "./styles.css";

applyAppearanceToDocument(loadAppearance());

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <App />
  </StrictMode>,
);
