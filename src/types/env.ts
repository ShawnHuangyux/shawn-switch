export interface EnvConflict {
  varName: string;
  varValue: string;
  sourceType: "system" | "file";
  sourcePath: string;
}
