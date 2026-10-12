#!/usr/bin/env node
// Read-only V6 gate. Run with: node scripts/check-trim-contract.mjs [--json]
// Dynamic translation expressions require human verification; candidates are
// locale matches, not proof that every possible runtime value is translated.
import { readdir, readFile } from "node:fs/promises";
import path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import ts from "typescript";

export const REVERSE_ALLOWLIST = Object.freeze([
  "get_default_cost_multiplier",
  "set_default_cost_multiplier",
  "get_pricing_model_source",
  "set_pricing_model_source",
]);

function staticStrings(expression) {
  if (!expression) return null;
  if (
    ts.isStringLiteral(expression) ||
    ts.isNoSubstitutionTemplateLiteral(expression)
  ) {
    return [expression.text];
  }
  if (ts.isParenthesizedExpression(expression))
    return staticStrings(expression.expression);
  if (ts.isConditionalExpression(expression)) {
    const yes = staticStrings(expression.whenTrue);
    const no = staticStrings(expression.whenFalse);
    return yes && no ? [...yes, ...no] : null;
  }
  if (ts.isArrayLiteralExpression(expression)) {
    const values = expression.elements.map(staticStrings);
    return values.every(Boolean) ? values.flat() : null;
  }
  return null;
}

function templatePattern(expression) {
  if (!expression || !ts.isTemplateExpression(expression)) return null;
  const escape = (value) => value.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
  return `^${escape(expression.head.text)}${expression.templateSpans
    .map((span) => `[^.]+${escape(span.literal.text)}`)
    .join("")}$`;
}

function isInvokeReference(expression, aliases, namespaces) {
  if (!expression) return false;
  if (ts.isParenthesizedExpression(expression))
    return isInvokeReference(expression.expression, aliases, namespaces);
  return (
    (ts.isIdentifier(expression) && aliases.has(expression.text)) ||
    (ts.isPropertyAccessExpression(expression) &&
      expression.name.text === "invoke" &&
      ts.isIdentifier(expression.expression) &&
      namespaces.has(expression.expression.text))
  );
}

function collectInvokeAliases(file, aliases, namespaces) {
  const declarations = [];
  const visit = (node) => {
    if (
      ts.isVariableDeclarationList(node) &&
      (node.flags & ts.NodeFlags.Const) !== 0
    ) {
      declarations.push(...node.declarations);
    }
    ts.forEachChild(node, visit);
  };
  visit(file);
  // A fixed point also handles alias chains irrespective of declaration order.
  let previousSize;
  do {
    previousSize = aliases.size;
    for (const declaration of declarations) {
      if (
        ts.isIdentifier(declaration.name) &&
        isInvokeReference(declaration.initializer, aliases, namespaces)
      ) {
        aliases.add(declaration.name.text);
      }
    }
  } while (aliases.size !== previousSize);
}

export function analyzeFrontend(code, filename) {
  const file = ts.createSourceFile(
    filename,
    code,
    ts.ScriptTarget.Latest,
    true,
  );
  const aliases = new Set(["invoke"]);
  const namespaces = new Set();
  for (const statement of file.statements) {
    if (
      !ts.isImportDeclaration(statement) ||
      statement.moduleSpecifier.text !== "@tauri-apps/api/core"
    )
      continue;
    const bindings = statement.importClause?.namedBindings;
    if (bindings && ts.isNamespaceImport(bindings))
      namespaces.add(bindings.name.text);
    if (bindings && ts.isNamedImports(bindings)) {
      for (const element of bindings.elements) {
        if ((element.propertyName ?? element.name).text === "invoke")
          aliases.add(element.name.text);
      }
    }
  }
  collectInvokeAliases(file, aliases, namespaces);
  const invokes = [];
  const translations = [];
  const dynamicInvokes = [];
  const dynamicTranslations = [];
  const visit = (node) => {
    if (ts.isCallExpression(node)) {
      const callee = node.expression;
      const isInvoke = isInvokeReference(callee, aliases, namespaces);
      const isTranslation =
        (ts.isIdentifier(callee) && callee.text === "t") ||
        (ts.isPropertyAccessExpression(callee) && callee.name.text === "t");
      if (isInvoke || isTranslation) {
        const argument = node.arguments[0];
        const line =
          file.getLineAndCharacterOfPosition(node.getStart()).line + 1;
        const location = { file: filename, line };
        const keys = staticStrings(argument);
        if (keys) {
          (isInvoke ? invokes : translations).push(
            ...keys.map((key) => ({ key, ...location })),
          );
        } else {
          (isInvoke ? dynamicInvokes : dynamicTranslations).push({
            expression: argument?.getText(file) ?? "<missing argument>",
            pattern: templatePattern(argument),
            ...location,
          });
        }
      }
    }
    ts.forEachChild(node, visit);
  };
  visit(file);
  return { invokes, translations, dynamicInvokes, dynamicTranslations };
}

export function parseHandlers(rust) {
  // Mask comments and ordinary/raw strings before looking for macro calls.
  // Raw-string hash delimiters must match, including byte raw strings.
  const uncommented = rust.replace(
    /b?r(#{0,255})"[\s\S]*?"\1|"(?:\\[\s\S]|[^"\\])*"|\/\/[^\n]*|\/\*[\s\S]*?\*\//g,
    " ",
  );
  const macros = [
    ...uncommented.matchAll(/\bgenerate_handler\s*!\s*\[([^\]]*)\]/g),
  ];
  if (!macros.length)
    throw new Error("No generate_handler! registration found in lib.rs");
  return [
    ...new Set(
      macros.flatMap(([, body]) =>
        body.split(",").flatMap((entry) => {
          const command = entry.trim();
          if (!command) return [];
          if (!/^(?:[A-Za-z_]\w*::)*[A-Za-z_]\w*$/.test(command)) {
            throw new Error(`Unsupported generate_handler! entry: ${command}`);
          }
          return [command.split("::").at(-1)];
        }),
      ),
    ),
  ].sort();
}

function flattenLocale(locale, prefix = "") {
  return Object.fromEntries(
    Object.entries(locale).flatMap(([key, value]) => {
      const fullKey = prefix ? `${prefix}.${key}` : key;
      return value && typeof value === "object" && !Array.isArray(value)
        ? Object.entries(flattenLocale(value, fullKey))
        : [[fullKey, value]];
    }),
  );
}

function placeholders(value) {
  return [
    ...new Set(
      [...value.matchAll(/{{\s*-?\s*([^{}]+?)\s*}}/g)].map((match) =>
        match[1].trim(),
      ),
    ),
  ].sort();
}

export function compareLocales(en, zh) {
  const english = flattenLocale(en);
  const chinese = flattenLocale(zh);
  return [...new Set([...Object.keys(english), ...Object.keys(chinese)])]
    .sort()
    .flatMap((key) => {
      if (!(key in english)) return [`Locale key only in zh: ${key}`];
      if (!(key in chinese)) return [`Locale key only in en: ${key}`];
      if (
        typeof english[key] !== "string" ||
        typeof chinese[key] !== "string"
      ) {
        return [`Locale value must be a string: ${key}`];
      }
      return JSON.stringify(placeholders(english[key])) ===
        JSON.stringify(placeholders(chinese[key]))
        ? []
        : [
            `Locale placeholders differ: ${key} (en=${placeholders(english[key])}; zh=${placeholders(chinese[key])})`,
          ];
    });
}

export function inspectContract({ frontend, rust, en, zh }) {
  const handlers = parseHandlers(rust);
  const registered = new Set(handlers);
  const invokes = frontend.flatMap((file) => file.invokes);
  const invoked = new Set(invokes.map(({ key }) => key));
  const unusedHandlers = handlers.filter(
    (key) => !invoked.has(key) && !REVERSE_ALLOWLIST.includes(key),
  );
  const english = flattenLocale(en);
  const chinese = flattenLocale(zh);
  const localeKeys = Object.keys(english).sort();
  const dynamicTranslations = frontend
    .flatMap((file) => file.dynamicTranslations)
    .map((entry) => ({
      ...entry,
      candidates: entry.pattern
        ? localeKeys.filter((key) => new RegExp(entry.pattern).test(key))
        : [],
    }));
  const location = (entry) => `${entry.file}:${entry.line}`;
  const errors = [
    ...compareLocales(en, zh),
    ...invokes
      .filter(({ key }) => !registered.has(key))
      .map(
        (entry) => `Unregistered invoke: ${entry.key} at ${location(entry)}`,
      ),
    ...unusedHandlers.map(
      (key) => `Registered command has no frontend invoke: ${key}`,
    ),
    ...frontend
      .flatMap((file) => file.dynamicInvokes)
      .map(
        (entry) =>
          `Dynamic invoke requires explicit verification: ${entry.expression} at ${location(entry)}`,
      ),
    ...frontend
      .flatMap((file) => file.translations)
      .filter(({ key }) => !(key in english) || !(key in chinese))
      .map(
        (entry) =>
          `Missing translation key: ${entry.key} at ${location(entry)}`,
      ),
  ];
  return {
    errors,
    unusedHandlers,
    dynamicTranslations,
    allowedUnusedHandlers: handlers.filter(
      (key) => !invoked.has(key) && REVERSE_ALLOWLIST.includes(key),
    ),
    counts: {
      files: frontend.length,
      handlers: handlers.length,
      invokes: invoked.size,
      localeKeys: localeKeys.length,
    },
  };
}

async function sourceFiles(directory) {
  const entries = await readdir(directory, { withFileTypes: true });
  const groups = await Promise.all(
    entries.map(async (entry) => {
      const filename = path.join(directory, entry.name);
      if (entry.isDirectory()) return sourceFiles(filename);
      return entry.isFile() &&
        /\.[cm]?[jt]sx?$/.test(entry.name) &&
        !/\.d\.ts$/.test(entry.name)
        ? [filename]
        : [];
    }),
  );
  return groups.flat().sort();
}

export async function checkRepository(root) {
  const files = await sourceFiles(path.join(root, "src"));
  const [frontend, rust, en, zh] = await Promise.all([
    Promise.all(
      files.map(async (file) =>
        analyzeFrontend(
          await readFile(file, "utf8"),
          path.relative(root, file),
        ),
      ),
    ),
    readFile(path.join(root, "src-tauri/src/lib.rs"), "utf8"),
    readFile(path.join(root, "src/i18n/locales/en.json"), "utf8").then(
      JSON.parse,
    ),
    readFile(path.join(root, "src/i18n/locales/zh.json"), "utf8").then(
      JSON.parse,
    ),
  ]);
  return inspectContract({ frontend, rust, en, zh });
}

if (
  process.argv[1] &&
  import.meta.url === pathToFileURL(path.resolve(process.argv[1])).href
) {
  try {
    const root = path.resolve(
      path.dirname(fileURLToPath(import.meta.url)),
      "..",
    );
    const result = await checkRepository(root);
    if (process.argv.includes("--json")) {
      console.log(JSON.stringify(result, null, 2));
    } else {
      console.log(
        `Trim contract: ${result.errors.length ? "FAIL" : "PASS"} ${JSON.stringify(result.counts)}`,
      );
      console.log(
        `Allowed unused cost commands: ${result.allowedUnusedHandlers.join(", ")}`,
      );
      for (const error of result.errors) console.error(error);
      for (const entry of result.dynamicTranslations) {
        console.log(
          `Review dynamic translation ${entry.file}:${entry.line}: ${entry.expression}`,
        );
        console.log(
          `  Candidates: ${entry.candidates.join(", ") || "unresolved; inspect value producer manually"}`,
        );
      }
    }
    process.exitCode = result.errors.length ? 1 : 0;
  } catch (error) {
    console.error(`Trim contract: FAIL ${error.message}`);
    process.exitCode = 1;
  }
}
