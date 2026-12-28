import { useRef, useState } from "react";
import { getSettings, saveSettings, type RoutingMode, type SettingsPublic } from "./api";

export function useSettingsForm() {
  const settingsRevision = useRef(0);
  const [mixedPortInput, setMixedPortInput] = useState("10818");
  const [routingMode, setRoutingMode] = useState<RoutingMode>("global");
  const [directRulesText, setDirectRulesText] = useState("");
  const [directRuleCount, setDirectRuleCount] = useState(0);
  const [autoStartOnBoot, setAutoStartOnBoot] = useState(false);
  const [autoStartCore, setAutoStartCore] = useState(false);
  const [autoCheckUpdates, setAutoCheckUpdates] = useState(true);

  function accept(cfg: SettingsPublic) {
    if (settingsRevision.current > (cfg.revision ?? 0)) return;
    settingsRevision.current = cfg.revision ?? 0;
    setMixedPortInput(String(cfg.mixedPort));
    setRoutingMode(cfg.routingMode);
    setDirectRulesText(cfg.directRules.join("\n"));
    setDirectRuleCount(cfg.directRules.length);
    setAutoStartOnBoot(cfg.autoStartOnBoot);
    setAutoStartCore(cfg.autoStartCore);
    setAutoCheckUpdates(cfg.autoCheckUpdates);
  }

  async function save() {
    const port = mixedPortInput.trim();
    const mixedPort = Number(port);
    if (!/^\d+$/.test(port) || !Number.isInteger(mixedPort) || mixedPort < 1024 || mixedPort > 65535) {
      throw new Error("混合代理端口必须是 1024 到 65535 之间的整数。");
    }
    const directRules = directRulesText.split(/\r?\n/).map((line) => line.trim())
      .filter((line) => line.length > 0 && !line.startsWith("#"));
    try {
      const result = await saveSettings({
        expectedRevision: settingsRevision.current, mixedPort, routingMode, directRules,
        autoStartOnBoot, autoStartCore, autoCheckUpdates,
      });
      accept(result.settings);
      return result;
    } catch (cause) {
      if ((cause as { code?: string })?.code === "revisionConflict") {
        accept(await getSettings());
        throw new Error("配置已变更，已载入最新设置，请核对后重新编辑。");
      }
      throw cause;
    }
  }
  return {
    accept, save, mixedPortInput, setMixedPortInput, routingMode, setRoutingMode, directRulesText,
    setDirectRulesText, directRuleCount, autoStartOnBoot, setAutoStartOnBoot, autoStartCore,
    setAutoStartCore, autoCheckUpdates, setAutoCheckUpdates,
  };
}
