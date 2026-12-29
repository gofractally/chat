// Use the same offline compiler and declarations as PsiDE's editor.
import { createHash } from "node:crypto";
import { readFile } from "node:fs/promises";
import { join, resolve } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import assert from "node:assert/strict";

const root = fileURLToPath(new URL("../", import.meta.url));
const sdk = process.argv[2] || process.env.PSIDE_SDK;
const output = process.argv[3];
if (!sdk) throw Error("Pass the PsiDE SDK directory as the first argument or set PSIDE_SDK.");
const load = name => import(pathToFileURL(resolve(sdk, name)).href);
const { readTree } = await load("host.mjs");
const { checkTypes } = await load("typecheck.mjs");
const project = await readTree(root);
const check = await checkTypes(project);
console.log(check.message);
if (!check.ok) process.exitCode = 1;
if (output) {
    for (const [service, stem] of [["chat", "chat"], ["chat-rpc", "chat-query"]]) {
        const schema = await readFile(join(output, "server", stem + ".schema.json"));
        const api = JSON.parse(schema.toString());
        const doc = JSON.parse(await readFile(join(output, "schema", service + ".docs.json"), "utf8"));
        assert.equal(doc.format, "psibase.api-docs");
        assert.equal(doc.version, 1);
        assert.equal(doc.service, api.service);
        assert.equal(doc.schemaSha256, createHash("sha256").update(schema).digest("hex"));
        const names = object => Object.keys(object).sort();
        assert.deepEqual(names(doc.actions), names(api.actions));
        const byName = new Map(api.types.types.map(({name, type}) => [name, type.value]));
        for (const [name, action] of Object.entries(api.actions)) {
            const declared = action.params.value;
            const params = declared.Type ? byName.get(declared.Type.type) : declared;
            const fields = params.Object?.members ?? [];
            assert.deepEqual(doc.actions[name].params.map(x => x.name), fields.map(x => x.name), name);
        }
        const types = api.types.types.filter(item => !item.name.startsWith("@"));
        assert.deepEqual(names(doc.types), types.map(item => item.name).sort());
        for (const { name, type } of types) {
            const fields = type.value.Object?.members ?? [];
            assert.deepEqual(doc.types[name].params.map(x => x.name), fields.map(x => x.name));
        }
        const count = Object.values(doc.actions).reduce((sum, item) => sum + item.params.length, 0);
        console.log(doc.service, names(doc.actions).length, "actions,", count, "parameters,", types.length, "types,", doc.schemaSha256);
    }
}
