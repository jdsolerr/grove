import {
  commands,
  type DevRunInfoDto,
  type DevTask,
  type EnvReportDto_Serialize,
  type EnvStatus_Serialize,
  type LocalPortDto_Serialize,
  type NodeInfo,
  type PythonInfo,
  type RustInfo,
  type SecretFinding,
} from "../bindings";

export type EnvStatus = EnvStatus_Serialize;
export type EnvReport = EnvReportDto_Serialize;
export type DevRunInfo = DevRunInfoDto;
export type LocalPortDto = LocalPortDto_Serialize;
export type { DevTask, NodeInfo, PythonInfo, RustInfo, SecretFinding };

export type DevOutputEvent = {
  run_id: number;
  task_id: string;
  worktree: string;
  stream: string;
  chunk: string;
  urls: string[];
};

export type DevExitEvent = {
  run_id: number;
  task_id: string;
  worktree: string;
  code: number | null;
  success: boolean;
};

export type DevLogLine = {
  id: number;
  run_id: number;
  task_id: string;
  stream: "stdout" | "stderr" | "info" | "err";
  text: string;
  endedWithNewline: boolean;
};

export const devCmds = commands;

/** Normaliza rutas entre formatos de Windows (`\\?\C:\...` vs `c:/...`) y POSIX para comparar worktrees. */
export const normWtPath = (p: string): string =>
  p.replace(/^\\\\\?\\/, "").replace(/\\/g, "/").replace(/\/+$/, "").toLowerCase();

/** Extrae `localhost:PORT` o `127.0.0.1:PORT` limpio para mostrar en badges. */
export const shortLocalUrl = (u: string): string => u.replace(/^https?:\/\//i, "");
