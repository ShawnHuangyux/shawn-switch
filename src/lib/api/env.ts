import { invoke } from "@tauri-apps/api/core";
import type { EnvConflict } from "@/types/env";

export async function checkEnvConflicts(app: string): Promise<EnvConflict[]> {
  return invoke<EnvConflict[]>("check_env_conflicts", { app });
}

export async function checkAllEnvConflicts(): Promise<
  Record<string, EnvConflict[]>
> {
  const apps = ["claude", "codex", "gemini", "grokbuild"];
  const entries = await Promise.all(
    apps.map(async (app) => {
      try {
        return [app, await checkEnvConflicts(app)] as const;
      } catch (error) {
        console.error(`Environment conflict check failed for ${app}:`, error);
        return [app, []] as const;
      }
    }),
  );
  return Object.fromEntries(entries);
}
