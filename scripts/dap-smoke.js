const { spawn } = require("child_process");
const fs = require("fs");
const os = require("os");
const path = require("path");

const VN = path.resolve(process.argv[2] || path.join(__dirname, "..", "target", "quick", "vn.exe"));
const TIMEOUT_MS = 20000;

const FILES = {
    "lib.vn": `export function double(value: int): int {
    const out = value * 2
    return out
}
`,
    "main.vn": `import { sleep, spawn } from "std:task"
import { double } from "./lib.vn"

class Point {
    x: int
    constructor(x: int) { this.x = x }
}

let counter = 40

function* numbers(): int {
    const first = 1
    yield first
}

async function background(seed: int): Task<void> {
    const inside = seed + 1
    print(inside)
}

function work(): int {
    const list = [new Point(7)]
    const total = double(counter)
    counter += 1
    return total
}

for (const n in numbers()) {
    print(n)
}
spawn(background(5))
await sleep(20)
print(work())
`,
};

FILES["throws.vn"] = `function fail(code: int): void {
    throw new Error("boom")
}

try {
    fail(3)
} catch (e) {
    print("caught")
}
let zero = 0
print(1 % zero)
`;

const MAIN_BREAKS = [13, 18, 24];
const LIB_BREAKS = [3];

function connect(cwd) {
    const child = spawn(VN, ["dap"], { cwd, stdio: ["pipe", "pipe", "inherit"] });
    const inbox = [];
    let buffer = Buffer.alloc(0);
    let seq = 0;
    let wake = () => {};
    child.stdout.on("data", (chunk) => {
        buffer = Buffer.concat([buffer, chunk]);
        for (;;) {
            const split = buffer.indexOf("\r\n\r\n");
            if (split < 0) break;
            const header = /Content-Length: (\d+)/.exec(buffer.subarray(0, split).toString());
            if (!header) throw new Error("the adapter wrote something that is not a DAP message");
            const end = split + 4 + Number(header[1]);
            if (buffer.length < end) break;
            inbox.push(JSON.parse(buffer.subarray(split + 4, end).toString()));
            buffer = buffer.subarray(end);
        }
        wake();
    });

    async function until(wanted, label) {
        const deadline = Date.now() + TIMEOUT_MS;
        for (;;) {
            const at = inbox.findIndex(wanted);
            if (at >= 0) return inbox.splice(at, 1)[0];
            if (Date.now() > deadline) throw new Error(`timeout waiting for ${label}`);
            await new Promise((resolve) => {
                wake = resolve;
                setTimeout(resolve, 100);
            });
        }
    }

    async function request(command, args) {
        const id = ++seq;
        const body = JSON.stringify({ seq: id, type: "request", command, arguments: args });
        child.stdin.write(`Content-Length: ${Buffer.byteLength(body)}\r\n\r\n${body}`);
        const reply = await until((m) => m.type === "response" && m.request_seq === id, command);
        if (!reply.success) throw new Error(`${command} failed: ${reply.message}`);
        return reply.body;
    }

    return { child, inbox, request, until };
}

const failures = [];

function expect(label, actual, wanted) {
    const a = JSON.stringify(actual);
    const w = JSON.stringify(wanted);
    if (a === w) console.log(`PASS ${label}`);
    else {
        console.log(`FAIL ${label}\n  expected ${w}\n  got      ${a}`);
        failures.push(label);
    }
}

async function thrownErrors(work) {
    const dap = connect(work);
    const { request, until } = dap;
    await request("initialize", {});
    await request("launch", { program: path.join(work, "throws.vn") });
    await request("setExceptionBreakpoints", { filters: ["thrown"] });
    await request("configurationDone");
    for (const [label, wanted] of [
        ["throw-stops", ["exception", "Error: boom", 2]],
        ["runtime-error-stops", ["exception", true, 11]],
    ]) {
        const { body } = await until((m) => m.event === "stopped", label);
        const [top] = (await request("stackTrace", { threadId: 1 })).stackFrames;
        const text = label === "throw-stops" ? body.text : body.text.length > 0;
        expect(label, [body.reason, text, top.line], wanted);
        await request("continue", { threadId: 1 });
    }
    await until((m) => m.event === "terminated", "terminated");
    const exited = new Promise((resolve) => dap.child.once("exit", resolve));
    dap.child.kill();
    await exited;
}

async function main() {
    const work = fs.mkdtempSync(path.join(os.tmpdir(), "vn-dap-smoke-"));
    for (const [name, text] of Object.entries(FILES)) fs.writeFileSync(path.join(work, name), text);
    const dap = connect(work);
    const { request, until } = dap;

    const variables = async (reference) => (await request("variables", { variablesReference: reference })).variables;
    const names = (list) => Object.fromEntries(list.map((v) => [v.name, v.value]));

    async function stop() {
        await until((m) => m.event === "stopped", "stopped");
        const [top] = (await request("stackTrace", { threadId: 1 })).stackFrames;
        const scopes = (await request("scopes", { frameId: 0 })).scopes;
        return {
            at: `${path.basename(top.source.path)}:${top.line}`,
            locals: await variables(scopes[0].variablesReference),
            globals: () => variables(scopes[1].variablesReference),
        };
    }

    const resume = () => request("continue", { threadId: 1 });
    const breakAt = (file, lines) =>
        request("setBreakpoints", {
            source: { path: path.join(work, file) },
            breakpoints: lines.map((line) => ({ line })),
        });

    await request("initialize", {});
    await request("launch", { program: path.join(work, "main.vn") });
    const bound = [...(await breakAt("main.vn", MAIN_BREAKS)).breakpoints, ...(await breakAt("lib.vn", LIB_BREAKS)).breakpoints];
    expect("breakpoints-verified", bound.map((b) => b.verified), [true, true, true, true]);
    await request("configurationDone");

    let paused = await stop();
    expect("generator-stops", paused.at, "main.vn:13");
    expect("generator-locals", names(paused.locals), { first: "1" });
    await resume();

    paused = await stop();
    expect("task-stops", paused.at, "main.vn:18");
    expect("task-locals", names(paused.locals), { inside: "6", seed: "5" });
    await resume();

    paused = await stop();
    expect("import-stops", paused.at, "lib.vn:3");
    expect("import-locals", names(paused.locals), { out: "80", value: "40" });
    await resume();

    paused = await stop();
    expect("locals-by-name", paused.at, "main.vn:24");
    expect("locals-values", names(paused.locals), { list: "[Point { x: 7 }]", total: "80" });
    const list = paused.locals.find((v) => v.name === "list");
    const [point] = await variables(list.variablesReference);
    expect("expand-array", point.value, "Point { x: 7 }");
    expect("expand-instance", names(await variables(point.variablesReference)), { x: "7" });
    expect("module-globals", names(await paused.globals()).counter, "40");

    await request("next", { threadId: 1 });
    paused = await stop();
    expect("step-over", paused.at, "main.vn:25");
    expect("step-effect", names(await paused.globals()).counter, "41");
    await resume();

    await until((m) => m.event === "terminated", "terminated");
    const output = dap.inbox
        .filter((m) => m.event === "output")
        .map((m) => m.body.output)
        .join("");
    expect("output-events", output.split("\n").filter(Boolean).sort(), ["1", "6", "80"]);

    const exited = new Promise((resolve) => dap.child.once("exit", resolve));
    dap.child.kill();
    await exited;
    await thrownErrors(work);
    fs.rmSync(work, { recursive: true, force: true });
}

main()
    .catch((error) => {
        console.log(`FAIL dap-smoke\n  ${error.message}`);
        failures.push("dap-smoke");
    })
    .finally(() => {
        if (failures.length) {
            console.log(`${failures.length} CHECKS FAILED`);
            process.exit(1);
        }
        console.log("ALL CHECKS PASSED");
        process.exit(0);
    });
