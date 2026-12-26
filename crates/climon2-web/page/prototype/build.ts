// From page/: bun install --frozen-lockfile --ignore-scripts && bun prototype/build.ts
import { BINDINGS, PREFERENCES, SETUP, row } from "../../../climon2-e2e/browser/fed";
import keyRow from "../../../climon2-core/key-row-names.json";
import { readFileSync } from "node:fs";

const text = (path: string) => readFileSync(path, "utf8");
const data = (path: string, mime: string) => `data:${mime};base64,${readFileSync(path).toString("base64")}`;
const css = (file: string): string => text(file).replace(/@import "([^"]+)";/g, (_, path) =>
  css(path.startsWith("@") ? `node_modules/${path}` : `src/${path}`));
const styles = css("src/main.css").replace(/\/assets\/([\w-]+\.woff2)/g, (_, font) => data(`src/fonts/${font}`, "font/woff2"));
const built = await Bun.build({
  entrypoints: ["prototype/local.ts"], target: "browser", minify: true,
  define: { FIXTURE: JSON.stringify({ setup: SETUP, preferences: {...PREFERENCES, key_row: keyRow.default}, bindings: BINDINGS, row: row("1") }) },
});
if (!built.success) throw new AggregateError(built.logs);
const script = (await built.outputs[0].text()).replace(/<\/script/gi, "<\\/script");
const page = text("src/index.html")
  .replace(/<link .*|<script .*<\/script>/g, "")
  .replace("</head>", () => `<meta http-equiv="Content-Security-Policy" content="connect-src 'none'; worker-src 'none'; form-action 'none'"><style>${styles}</style></head>`)
  .replace("/assets/logo.png", data("src/icons/logo.png", "image/png"))
  .replace("</body>", () => `<script type="module">${script}</script></body>`);
const output = "../../../target/climon2-poc.html";
await Bun.write(output, text("prototype/story.html").replace("PRODUCT_DOCUMENT", () => JSON.stringify(page).replaceAll("<", "\\u003c")));
console.log(`Open ${output}`);
