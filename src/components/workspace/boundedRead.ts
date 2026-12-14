export class ReadTimeout extends Error {}

// Only time out read-only calls. Tauri may still deliver the abandoned response.
export async function boundedRead<T>(
  request: Promise<T>,
  ms = 5000,
): Promise<T> {
  let timer: number | undefined;
  try {
    const timeout = new Promise<never>((_, reject) => {
      timer = window.setTimeout(
        () => reject(new ReadTimeout("读取状态超时")),
        ms,
      );
    });
    return await Promise.race([request, timeout]);
  } finally {
    window.clearTimeout(timer);
  }
}
