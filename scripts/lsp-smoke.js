const { spawn } = require("child_process");
const fs = require("fs");
const path = require("path");

const ROOT = path.join(__dirname, "..");
const VN = process.argv[2] || path.join(ROOT, "target", "quick", "vn.exe");
const FILE = process.argv[3];
const LINE = parseInt(process.argv[4] || "5", 10);
const CHAR = parseInt(process.argv[5] || "8", 10);

const child = spawn(VN, ["lsp"], { stdio: ["pipe", "pipe", FILE ? "inherit" : "ignore"] });
let buf = Buffer.alloc(0);
let seq = 0;
const pending = new Map();

function send(method, params, id) {
  const msg = { jsonrpc: "2.0", method };
  if (id !== undefined) msg.id = id;
  if (params !== undefined) msg.params = params;
  const body = Buffer.from(JSON.stringify(msg));
  child.stdin.write(
    Buffer.concat([Buffer.from(`Content-Length: ${body.length}\r\n\r\n`), body])
  );
  return id;
}
function req(method, params) {
  const id = ++seq;
  return new Promise((resolve) => {
    pending.set(id, resolve);
    send(method, params, id);
  });
}
function notify(method, params) {
  send(method, params);
}

child.stdout.on("data", (chunk) => {
  buf = Buffer.concat([buf, chunk]);
  for (;;) {
    const h = buf.indexOf("\r\n\r\n");
    if (h < 0) break;
    const m = /Content-Length: (\d+)/i.exec(buf.subarray(0, h).toString());
    if (!m) break;
    const n = parseInt(m[1], 10);
    if (buf.length < h + 4 + n) break;
    const body = JSON.parse(buf.subarray(h + 4, h + 4 + n).toString());
    buf = buf.subarray(h + 4 + n);
    if (body.id !== undefined && pending.has(body.id)) {
      pending.get(body.id)(body);
      pending.delete(body.id);
    } else if (body.method && FILE) {
      console.log(`N ${body.method} ${JSON.stringify(body.params).slice(0, 160)}`);
    }
  }
});

async function open(file) {
  const text = fs.readFileSync(file, "utf8");
  const uri = "file:///" + path.resolve(file).replace(/\\/g, "/");
  notify("textDocument/didOpen", {
    textDocument: { uri, languageId: "vn", version: 1, text },
  });
  await new Promise((r) => setTimeout(r, 2500));
  return { uri, lines: text.split("\n") };
}

async function inspect(caps) {
  const { uri } = await open(FILE);
  console.log("CAPS typeHierarchy=" + JSON.stringify(caps.typeHierarchyProvider));
  console.log("CAPS semanticTokens=" + JSON.stringify(caps.semanticTokensProvider && { full: !!caps.semanticTokensProvider.full, range: !!caps.semanticTokensProvider.range }));
  const sem = await req("textDocument/semanticTokens/full", { textDocument: { uri } });
  const data = sem.result && sem.result.data;
  console.log("SEMANTIC tokens=" + (data ? data.length : "NULL"));
  const prep = await req("textDocument/prepareTypeHierarchy", {
    textDocument: { uri },
    position: { line: LINE, character: CHAR },
  });
  console.log("PREPARE " + JSON.stringify(prep.result));
  if (prep.result && prep.result[0]) {
    const sup = await req("typeHierarchy/supertypes", { item: prep.result[0] });
    console.log("SUPERS " + JSON.stringify(sup.result));
  }
  const hover = await req("textDocument/hover", {
    textDocument: { uri },
    position: { line: LINE, character: CHAR },
  });
  console.log("HOVER " + JSON.stringify(hover.result && hover.result.contents).slice(0, 200));
}

const VARIANT = "Variante de enumeración";
const NAMESPACE = "Espacio de nombres";

const CHECKS = [
  { file: "tests/helpers/homonyms.vn", clean: true, at: [] },
  {
    file: "tests/helpers/parallel-namespace-user.vn",
    clean: true,
    at: [
      {
        line: "import * as workers",
        word: "workers",
        token: "namespace",
        hover: ["  struct Canvas\n  struct Pixel\n  type Point", "  enum Shape\n"],
        lacks: ["class Canvas", "::", "#", "__ext"],
      },
    ],
    complete: [
      { line: "return await workers.square", after: "workers.", labels: ["Pixel", "Shape", "square"] },
    ],
  },
  {
    file: "tests/exported-constants-keep-their-type.test.vn",
    at: [
      { line: "import { ages, early", word: "ages", token: "variable.readonly", hover: ["const ages"], definition: "const ages" },
      { line: "import { ages, early", word: "early", token: "function", definition: "function early" },
      { line: "import { ages, early", word: "text", token: "variable.readonly" },
    ],
  },
  {
    file: "tests/enum-variants-carry-their-data.test.vn",
    at: [
      { line: "    Text(value: str)", word: "Text", hover: ["Tree.Text(value: str)", VARIANT], definition: "Text(value: str)" },
      { line: "return Tree.Text(", word: "Text", token: "enumMember", hover: ["Tree.Text(value: str)", VARIANT], definition: "Text(value: str)" },
      { line: "Text(value) =>", word: "Text", token: "enumMember", hover: ["Tree.Text(value: str)", VARIANT], definition: "Text(value: str)" },
      { line: "Leaf => 1", word: "Leaf", token: "enumMember", hover: ["Tree.Leaf", VARIANT] },
    ],
  },
  {
    file: "tests/match-patterns.test.vn",
    at: [
      { line: "Rect(w: float, h: float)", word: "w", hover: ["w: float", "`Shape.Rect`"], definition: "Rect(w: float" },
      { line: "Rect { w: 2.0, h }", word: "w", hover: ["w: float", "`Shape.Rect`"], definition: "Rect(w: float" },
      { line: "Rect { w: 2.0, h }", word: "Rect", token: "enumMember", definition: "Rect(w: float" },
      { line: "{ x: 0, y } => `onY", word: "x", hover: ["x: int", "`Point`"], definition: "x: int" },
      { line: "Full(T)", word: "T", definition: "enum Box<out T>" },
      { line: "Full(T)", word: "Full", hover: ["Box.Full(T)", VARIANT] },
      { line: "Full(n) => n + 1", word: "Full", hover: ["Box.Full(T)", VARIANT] },
      { line: "Full(n) => n + 1", word: "n", hover: ["let n: int"] },
    ],
  },
  {
    file: "tests/types-of-a-whole-module-import.test.vn",
    clean: true,
    at: [
      { line: "const two: lib.Nest.Two<int>", word: "lib", token: "namespace", hover: ["namespace lib", NAMESPACE] },
      { line: "const two: lib.Nest.Two<int>", word: "Nest", token: "namespace", hover: ["namespace Nest {", NAMESPACE], definition: "namespace Nest" },
      { line: "const two: lib.Nest.Two<int>", word: "Two", token: "type", hover: ["type Two<T> = {"], definition: "type Two<T>" },
      { line: "left: new lib.Nest.In<int>(1)", word: "Nest", token: "namespace", hover: ["namespace Nest {", NAMESPACE] },
      { line: "left: new lib.Nest.In<int>(1)", word: "left", hover: ["left: Nest.In<int>"], definition: "type Two<T>" },
      { line: "const two: lib.Nest.Two<int>", word: "int", definition: "class int" },
      { line: "left: new lib.Nest.In<int>(1)", word: "In", token: "class", hover: ["class In<T> {"], definition: "class In<T>" },
      { line: "= lib.Color.Blue;", word: "Blue", token: "enumMember", hover: ["Color.Blue", VARIANT], definition: "Blue" },
    ],
    complete: [
      { line: "const two: lib.Nest.Two<int>", after: "lib.", labels: ["Nest", "Color", "Base"] },
      { line: "const two: lib.Nest.Two<int>", after: "Nest.", labels: ["In", "Two"] },
    ],
  },
  {
    file: "tests/extensions.test.vn",
    at: [
      { line: "doubled(): int {", word: "doubled", token: "method.declaration", hover: ["function doubled(): int", "`Slot`"], definition: "doubled(): int {" },
      { line: "get label(): str", word: "label", hover: ["label: str", "`Slot`"], definition: "get label(): str" },
      { line: "isEven(): bool", word: "isEven", definition: "isEven(): bool {" },
      { line: "extension SlotOps on Slot", word: "on", definition: "0 locations" },
      { line: "\"hello\".shout()", word: "shout", definition: "shout()" },
      { line: "this.value = s.length", word: "length", definition: "length" },
    ],
  },
  {
    file: "tests/homonymous-declarations-are-distinct.test.vn",
    clean: true,
    at: [
      { line: "type Tagged<T> = { id: Id, tag: T }", word: "id", definition: "type Tagged<T>" },
      { line: "return tagged.id + tagged.tag.length", word: "tag", hover: ["tag: str"], definition: "type Tagged<T>" },
    ],
  },
];

function tokensOf(legend, data) {
  const found = new Map();
  let line = 0;
  let character = 0;
  for (let i = 0; i < data.length; i += 5) {
    if (data[i]) character = 0;
    line += data[i];
    character += data[i + 1];
    const modifiers = legend.tokenModifiers.filter((_, bit) => (data[i + 4] >> bit) & 1);
    found.set(`${line}:${character}`, [legend.tokenTypes[data[i + 3]], ...modifiers].join("."));
  }
  return found;
}

async function verify(caps) {
  const failures = [];
  let passed = 0;
  const expect = (where, what, actual, holds) => {
    if (holds) passed += 1;
    else failures.push(`${where}: expected ${what}, got ${JSON.stringify(actual)}`);
  };
  for (const { file, at, clean = false, complete = [] } of CHECKS) {
    const { uri, lines } = await open(path.join(ROOT, file));
    const sem = await req("textDocument/semanticTokens/full", { textDocument: { uri } });
    const tokens = tokensOf(caps.semanticTokensProvider.legend, sem.result.data);
    if (clean) {
      const report = (await req("textDocument/diagnostic", { textDocument: { uri } })).result;
      const errors = report.items.filter((item) => item.severity === 1).map((item) => item.message);
      expect(file, "no errors", errors, errors.length === 0);
    }
    const lineWith = (text) => {
      const line = lines.findIndex((candidate) => candidate.includes(text));
      if (line < 0) throw new Error(`${file} has no line with ${text}`);
      return line;
    };
    for (const check of at) {
      const line = lineWith(check.line);
      const start = lines[line].indexOf(check.line);
      const character = start + lines[line].slice(start).search(new RegExp(`\\b${check.word}\\b`));
      const where = `${file}:${line + 1}:${character + 1} ${check.word}`;
      const position = { textDocument: { uri }, position: { line, character } };
      if (check.token) {
        const token = tokens.get(`${line}:${character}`);
        expect(where, `token ${check.token}`, token, token === check.token);
      }
      if (check.hover) {
        const hover = (await req("textDocument/hover", position)).result;
        const value = hover ? hover.contents.value : "";
        for (const part of check.hover) expect(where, `hover with ${part}`, value, value.includes(part));
        for (const part of check.lacks || []) expect(where, `hover without ${part}`, value, !value.includes(part));
      }
      if (check.definition) {
        const target = [].concat((await req("textDocument/definition", position)).result || []);
        const text = target.length === 1
          ? fs.readFileSync(new URL(target[0].uri), "utf8").split("\n")[target[0].range.start.line]
          : `${target.length} locations`;
        expect(where, `definition at ${check.definition}`, text, text.includes(check.definition));
      }
    }
    for (const { line: text, after, labels } of complete) {
      const line = lineWith(text);
      const character = lines[line].indexOf(after, lines[line].indexOf(text)) + after.length;
      const answer = (await req("textDocument/completion", { textDocument: { uri }, position: { line, character } })).result;
      const offered = ((answer && answer.items) || answer || []).map((item) => item.label);
      const where = `${file}:${line + 1}:${character + 1} ${after}`;
      for (const label of labels) expect(where, `completion ${label}`, offered.slice(0, 20), offered.includes(label));
    }
  }
  for (const failure of failures) console.error("FAIL " + failure);
  console.log(`CHECKS passed=${passed} failed=${failures.length}`);
  return failures.length === 0;
}

(async () => {
  const caps = (await req("initialize", { processId: null, rootUri: null, capabilities: {} })).result.capabilities;
  notify("initialized", {});
  const ok = FILE ? (await inspect(caps), true) : await verify(caps);
  child.kill();
  process.exit(ok ? 0 : 1);
})().catch((e) => {
  console.error("SMOKE_FAIL", e);
  child.kill();
  process.exit(1);
});
setTimeout(() => { console.error("TIMEOUT"); child.kill(); process.exit(2); }, 60000).unref();
