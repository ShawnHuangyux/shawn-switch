import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
} from "react";
import { workspaceApi, type ActivationRun } from "@/lib/api/workspace";

import { boundedRead, ReadTimeout } from "./boundedRead";
const POLL_MS = 1000;

const MAX_BACKOFF_MS = 8000;
export function sameRun(a: ActivationRun, b: ActivationRun) {
  return (
    a.operationId === b.operationId &&
    a.connectionId === b.connectionId &&
    a.revision === b.revision
  );
}

type Progress = { elapsed: number; reading: boolean; warning: string };
const idle: Progress = { elapsed: 0, reading: false, warning: "" };

export function useRunPolling(
  run: ActivationRun | null,
  onResult: (next: ActivationRun | null) => void,
  mayConfirmMissing: (id: string) => boolean,
) {
  const [progress, setProgress] = useState(idle);
  const inFlight = useRef<{
    id: string;
    request: Promise<ActivationRun | null>;
  } | null>(null);
  const refreshNow = useRef<() => void>(() => {});
  const receive = useRef(onResult);
  const allowMissing = useRef(mayConfirmMissing);
  useLayoutEffect(() => {
    receive.current = onResult;
    allowMissing.current = mayConfirmMissing;
  }, [onResult, mayConfirmMissing]);

  // The first journal read after a lost activation response shares the poller's request.
  const readRun = useCallback((id: string) => {
    if (inFlight.current?.id === id) return inFlight.current.request;
    // A missing record from a read started before rejection proves nothing.
    const fresh = allowMissing.current(id);
    const request = boundedRead(workspaceApi.run(id))
      .then((next) => {
        if (!next && !(fresh && allowMissing.current(id)))
          throw new Error("操作记录待确认");
        return next;
      })
      .finally(() => {
        if (inFlight.current?.request === request) inFlight.current = null;
      });
    inFlight.current = { id, request };
    return request;
  }, []);

  const id = run?.state === "running" ? run.operationId : null;
  const connectionId = run?.connectionId;
  const revision = run?.revision;
  useEffect(() => {
    setProgress(idle);
    if (!id) return;
    const started = Date.now();
    let active = true;
    let reading = false;
    let timer: number;
    let delay = POLL_MS;
    const clock = window.setInterval(() => {
      const elapsed = Math.floor((Date.now() - started) / 1000);
      setProgress((prev) => ({ ...prev, elapsed }));
    }, 1000);

    const poll = async () => {
      if (!active || reading) return;
      window.clearTimeout(timer);
      reading = true;
      setProgress((prev) => ({ ...prev, reading: true }));
      let warning = "";
      try {
        const next = await readRun(id);
        if (!active) return;
        if (
          next &&
          (next.operationId !== id ||
            next.connectionId !== connectionId ||
            next.revision !== revision)
        ) {
          warning = "暂未查到匹配的操作记录";
        } else {
          receive.current(next);
        }
      } catch (error) {
        warning =
          error instanceof ReadTimeout ? "查询超时" : "暂时无法查询操作状态";
      }
      if (!active) return;
      reading = false;
      delay = warning ? Math.min(MAX_BACKOFF_MS, delay * 2) : POLL_MS;
      setProgress((prev) => ({
        ...prev,
        reading: false,
        warning: warning ? `${warning}，${delay / 1000} 秒后自动重试。` : "",
      }));
      timer = window.setTimeout(poll, delay);
    };
    refreshNow.current = poll;
    timer = window.setTimeout(poll, delay);
    return () => {
      active = false;
      window.clearTimeout(timer);
      window.clearInterval(clock);
    };
  }, [id, connectionId, revision, readRun]);
  return { ...progress, readRun, queryNow: () => refreshNow.current() };
}
