import { useMutation, useQuery } from "@tanstack/react-query";
import { keys } from "../api";
import type { Tone } from "./format";
import { moduleAction } from "@/lib/query";
import { commands } from "@/lib/bindings";
import type { AscApp_Serialize, AscStatus_Serialize } from "@/lib/bindings";
export type AscApp = AscApp_Serialize;
export type AscStatus = AscStatus_Serialize;

export type AscVersion = {
  id: string;
  versionString: string;
  state: string;
  platform: string;
  createdDate: string | null;
  releaseType: string | null;
};

export type AscBuild = {
  id: string;
  number: string;
  marketingVersion: string | null;
  uploadedDate: string | null;
  processingState: string;
  expired: boolean;
};

export type AscSnapshot = {
  app: AscApp;
  version: AscVersion | null;
  versionLabel: string | null;
  versionTone: Tone;
  liveVersion: string | null;
  builds: AscBuild[];
  buildLabel: string | null;
  buildTone: Tone;
  note: string | null;
  connectUrl: string;
  checkedAt: string;
};

const ascKey = [...keys.all, "appstore"] as const;

export const useAscStatus = () =>
  useQuery({ queryKey: ascKey, queryFn: () => commands.integrationsAscStatus() });

const useAscMutation = moduleAction(keys.all);

/** Import a .p8 the owner picked; Rust reads the file, the webview never sees the key. */
export const useImportAscKey = () =>
  useAscMutation((path: string) => commands.integrationsAscImportKey(path), "Private key saved to the keychain.");

export const useSaveAscKey = () =>
  useAscMutation((pem: string) => commands.integrationsAscSaveKey(pem), "Private key saved to the keychain.");

export const useRemoveAscKey = () =>
  useAscMutation(() => commands.integrationsAscRemoveKey(), "Private key removed.");

/** Lists the apps the key can see; errors are shown inline by the caller. */
export const useTestAscKey = () => useMutation({ mutationFn: () => commands.integrationsAscTest() });

export const useAscCheckNow = () =>
  useAscMutation(() => commands.integrationsAscCheckNow(), "App Store status checked.");

/** For the ⌘K command, outside React. */
export const ascCheckNow = () => commands.integrationsAscCheckNow();
