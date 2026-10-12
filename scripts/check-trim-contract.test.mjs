import assert from "node:assert/strict";
import test from "node:test";
import { mkdtemp, mkdir, readFile, rm, writeFile } from "node:fs/promises";
import os from "node:os";
import path from "node:path";
import {
  analyzeFrontend,
  checkRepository,
  compareLocales,
  inspectContract,
  parseHandlers,
  REVERSE_ALLOWLIST,
} from "./check-trim-contract.mjs";

const source = (code) => analyzeFrontend(code, "fixture.tsx");
const handler = (commands) =>
  `tauri::generate_handler![${commands.join(",")} ]`;

test("finds generic multiline invoke and retains get_init_error", () => {
  const frontend = source(`
    import { invoke } from "@tauri-apps/api/core";
    invoke<{
      message: string;
    }>(
      "get_init_error",
    );
  `);
  assert.deepEqual(
    frontend.invokes.map(({ key }) => key),
    ["get_init_error"],
  );
  const result = inspectContract({
    frontend: [frontend],
    rust: handler(["commands::get_init_error"]),
    en: {},
    zh: {},
  });
  assert.deepEqual(result.errors, []);
  assert.deepEqual(result.unusedHandlers, []);
});

test("missing registered invoke fails the forward contract", () => {
  const result = inspectContract({
    frontend: [source('invoke<string>("missing_command")')],
    rust: handler(["commands::existing_command"]),
    en: {},
    zh: {},
  });
  assert.ok(result.errors.some((error) => error.includes("missing_command")));
});

test("only the four cost commands may have no frontend caller", () => {
  assert.deepEqual(REVERSE_ALLOWLIST, [
    "get_default_cost_multiplier",
    "set_default_cost_multiplier",
    "get_pricing_model_source",
    "set_pricing_model_source",
  ]);
  const result = inspectContract({
    frontend: [],
    rust: handler([...REVERSE_ALLOWLIST, "get_init_error"]),
    en: {},
    zh: {},
  });
  assert.deepEqual(result.unusedHandlers, ["get_init_error"]);
  assert.equal(result.errors.length, 1);
});

test("parses local and qualified Rust handlers without commented entries", () => {
  assert.deepEqual(
    parseHandlers(`// tauri::generate_handler![fake]
      tauri::generate_handler![
        commands::get_init_error, /* commands::retired, */
        update_tray_menu, // commands::also_retired,
      ]`),
    ["get_init_error", "update_tray_menu"],
  );
  assert.throws(() => parseHandlers("fn main() {}"), /generate_handler/);
});

test("handles imported aliases and namespace invoke", () => {
  const frontend = source(`
    import { invoke as call } from "@tauri-apps/api/core";
    import * as core from "@tauri-apps/api/core";
    call<boolean>("alias_command");
    core.invoke("namespace_command");
    // invoke("comment_command")
    const example = 'invoke("string_command")';
  `);
  assert.deepEqual(
    frontend.invokes.map(({ key }) => key),
    ["alias_command", "namespace_command"],
  );
});

test("Rust string and raw string examples cannot register commands", () => {
  assert.deepEqual(
    parseHandlers(`
      const EXAMPLE: &str = "generate_handler![string_fake]";
      const RAW: &str = r#"generate_handler![raw_fake]"#;
      const RAW_QUOTES: &str = r##"" generate_handler![quoted_fake] ""##;
      const BYTES: &[u8] = br#"generate_handler![bytes_fake]"#;
      tauri::generate_handler![commands::real]
    `),
    ["real"],
  );
  assert.throws(
    () => parseHandlers('const EXAMPLE: &str = "generate_handler![fake]";'),
    /No generate_handler/,
  );
});

test("finds const invoke aliases including namespace aliases and alias chains", () => {
  const frontend = source(`
    import { invoke as original } from "@tauri-apps/api/core";
    import * as core from "@tauri-apps/api/core";
    const call = original;
    const second = call;
    const namespaceCall = core.invoke;
    call<string>("direct_alias");
    second("chained_alias");
    namespaceCall("namespace_alias");
    second(commandName);
  `);
  assert.deepEqual(
    frontend.invokes.map(({ key }) => key),
    ["direct_alias", "chained_alias", "namespace_alias"],
  );
  assert.equal(frontend.dynamicInvokes.length, 1);
  assert.equal(frontend.dynamicInvokes[0].expression, "commandName");
});

test("compares nested keys and interpolation names independent of order", () => {
  assert.deepEqual(
    compareLocales(
      { nested: { label: "{{one}} / {{two}}" } },
      { nested: { label: "{{two}} / {{one}}" } },
    ),
    [],
  );
  const errors = compareLocales(
    { nested: { label: "{{count}}", absent: "Hello" } },
    { nested: { label: "{{amount}}", extra: "你好" } },
  );
  assert.equal(errors.length, 3);
  assert.ok(errors.some((error) => error.includes("nested.label")));
  assert.ok(errors.some((error) => error.includes("nested.absent")));
  assert.ok(errors.some((error) => error.includes("nested.extra")));
});

test("detects missing static translation keys and both conditional branches", () => {
  const frontend = source(`t("present"); t("missing");
    t(expanded ? "collapse" : "expand");`);
  const result = inspectContract({
    frontend: [frontend],
    rust: handler([]),
    en: { present: "yes", collapse: "close", expand: "open" },
    zh: { present: "是", collapse: "关闭", expand: "展开" },
  });
  assert.equal(result.errors.length, 1);
  assert.match(result.errors[0], /missing/);
});

test("dynamic translations list candidate keys without pretending to resolve expressions", () => {
  const result = inspectContract({
    frontend: [source("t(`levels.${level}`); t(preset.nameKey);")],
    rust: handler([]),
    en: { levels: { info: "Info", error: "Error" } },
    zh: { levels: { info: "信息", error: "错误" } },
  });
  assert.deepEqual(result.errors, []);
  assert.equal(result.dynamicTranslations.length, 2);
  assert.deepEqual(result.dynamicTranslations[0].candidates, [
    "levels.error",
    "levels.info",
  ]);
  assert.equal(result.dynamicTranslations[1].expression, "preset.nameKey");
});

test("dynamic invokes cannot silently bypass the forward contract", () => {
  const result = inspectContract({
    frontend: [source("invoke(commandName)")],
    rust: handler([]),
    en: {},
    zh: {},
  });
  assert.ok(result.errors.some((error) => error.includes("Dynamic invoke")));
});

test("handles translation fallback arrays, parentheses and invalid locale values", () => {
  const frontend = source('t([("first"), "second"]); t(["prefix", computed]);');
  assert.deepEqual(
    frontend.translations.map(({ key }) => key),
    ["first", "second"],
  );
  assert.equal(frontend.dynamicTranslations.length, 1);
  assert.match(
    compareLocales({ invalid: 1 }, { invalid: "value" })[0],
    /must be a string/,
  );
  assert.throws(
    () => parseHandlers("generate_handler![not-a-command]"),
    /Unsupported/,
  );
});

test("repository scan traverses source directories and reads without changing files", async () => {
  const root = await mkdtemp(path.join(os.tmpdir(), "trim-contract-test-"));
  try {
    await mkdir(path.join(root, "src/nested"), { recursive: true });
    await mkdir(path.join(root, "src/i18n/locales"), { recursive: true });
    await mkdir(path.join(root, "src-tauri/src"), { recursive: true });
    const files = {
      "src/nested/component.tsx":
        'invoke<string>("get_init_error"); t("label");',
      "src/nested/ambient.d.ts":
        "declare const invoke: (name: string) => void;",
      "src/nested/ignored.txt": 'invoke("ignored_command");',
      "src/i18n/locales/en.json": JSON.stringify({ label: "Hello {{name}}" }),
      "src/i18n/locales/zh.json": JSON.stringify({ label: "你好 {{name}}" }),
      "src-tauri/src/lib.rs": handler([
        "commands::get_init_error",
        ...REVERSE_ALLOWLIST,
      ]),
    };
    await Promise.all(
      Object.entries(files).map(([filename, contents]) =>
        writeFile(path.join(root, filename), contents),
      ),
    );
    const result = await checkRepository(root);
    assert.deepEqual(result.errors, []);
    assert.deepEqual(result.counts, {
      files: 1,
      handlers: 5,
      invokes: 1,
      localeKeys: 1,
    });
    for (const [filename, contents] of Object.entries(files)) {
      assert.equal(await readFile(path.join(root, filename), "utf8"), contents);
    }
  } finally {
    await rm(root, { recursive: true, force: true });
  }
});
