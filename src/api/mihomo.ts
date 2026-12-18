import { invoke } from "@tauri-apps/api/core";

export interface MihomoNode {
  name: string;
  type: string;
}

export interface MihomoNodes {
  selected: string;
  autoAvailable: boolean;
  geminiAutoNode?: string | null;
  proxies: MihomoNode[];
}

export const hasSubscription = () => invoke<boolean>("has_subscription");
export const saveSubscription = (url: string) => invoke<void>("save_subscription", { url });
export const listNodes = () => invoke<MihomoNodes>("list_nodes");
export const updateJms = () => invoke<MihomoNodes>("update_jms");
export const selectNode = (name: string) => invoke<MihomoNodes>("select_node", { name });
export const measureNode = (name: string) => invoke<number | null>("measure_node", { name });
export const measureNodeGemini = (name: string) =>
  invoke<number | null>("measure_node_gemini", { name });
