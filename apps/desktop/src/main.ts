import "@fontsource/onest/400.css";
import "@fontsource/onest/500.css";
import "@fontsource/onest/600.css";
import "@fontsource/onest/700.css";
import "@fontsource/fredoka/500.css";
import "@fontsource/fredoka/600.css";
import "./styles/main.scss";

import { createApp } from "vue";
import App from "./App.vue";
import ParentShell from "./ParentShell.vue";
import { resolveAppMode } from "./appMode";
import { applyEnvironmentPreferences } from "./theme";

const motion = applyEnvironmentPreferences(document.documentElement, window);
// Kip Rust tarafından belirlenir (`kindora-desktop --parent`). Okunamazsa
// çocuk arayüzü açılır: ebeveyn arayüzü asla varsayılan değildir.
void resolveAppMode().then((mode) => {
  if (mode === "parent") {
    document.title = "Kindora — Ebeveyn paneli";
    createApp(ParentShell).mount("#app");
  } else {
    createApp(App, { motion }).mount("#app");
  }
});
