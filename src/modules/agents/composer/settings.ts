import { SETTING_KEYS } from "@/lib/bindings";
import { useSetting } from "@/lib/settings";
import { PERMISSION_MODES, type PermissionMode } from "../api";
import { normaliseSendKey, type SendKey } from "./keys";

/** A stored value that is not a known mode falls back to Auto, the original default. */
export function normaliseMode(v: unknown): PermissionMode {
  return PERMISSION_MODES.find((m) => m.id === v)?.id ?? "auto";
}

export const useSendKey = (): SendKey => normaliseSendKey(useSetting<unknown>(SETTING_KEYS.agentsSendKey, "modEnter"));

export const useDefaultPermissionMode = (): PermissionMode => normaliseMode(useSetting<unknown>(SETTING_KEYS.agentsDefaultPermissionMode, "auto"));
