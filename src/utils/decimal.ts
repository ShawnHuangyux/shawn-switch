const NON_NEGATIVE_DECIMAL_REGEX = /^\d+(?:\.\d+)?$/;

/** Whether `value` is a plain non-negative decimal such as "1" or "0.75". */
export function isNonNegativeDecimalString(value: string): boolean {
  const trimmed = value.trim();
  if (!NON_NEGATIVE_DECIMAL_REGEX.test(trimmed)) return false;
  return Number.isFinite(Number(trimmed));
}
