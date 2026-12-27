// Use the same offline compiler and declarations as PsiDE's editor.
import { readFile } from "node:fs/promises";
import { join, resolve } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import process from "node:process";
import assert from "node:assert/strict";

// The SDK path is supplied at runtime. Keep the interfaces explicit so
// TypeScript also checks the diagnostic and schema-document comparisons.
type Project = Map<string, Uint8Array>;
type Signature = { params: Array<{ name: string }> };
interface Docs {
    service: string;
    schemaSha256: string;
    actions: Record<string, Signature>;
    types: Record<string, Signature>;
}
interface Api {
    actions: Record<string, unknown>;
    types: { types: Array<{ name: string; type: { value: { Object?: { members: Array<{ name: string }> } } } }> };
}
interface Modules {
    "host.mjs": { readTree(path: string): Promise<Project> };
    "typecheck.mjs": { checkTypes(files: Project): Promise<{ ok: boolean; message: string }> };
    "schema-docs.mjs": {
        generateDocs(schema: Uint8Array, files: Array<{ path: string; language: "rust"; data: Uint8Array }>): Promise<Uint8Array>;
        readDocs(bytes: Uint8Array, schema: Uint8Array): Promise<Docs>;
    };
}

const root = fileURLToPath(new URL("../", import.meta.url));
const sdk = process.argv[2] || process.env.PSIDE_SDK;
const output = process.argv[3];
if (!sdk) throw Error("Pass the PsiDE SDK directory as the first argument or set PSIDE_SDK.");
const load = <K extends keyof Modules>(name: K): Promise<Modules[K]> => import(pathToFileURL(resolve(sdk, name)).href);
const { readTree } = await load("host.mjs");
const { checkTypes } = await load("typecheck.mjs");
const project = await readTree(root);
const check = await checkTypes(project);
console.log(check.message);
if (!check.ok) process.exitCode = 1;
if (output) {
    const { generateDocs, readDocs } = await load("schema-docs.mjs");
    for (const service of ["chat", "chat-rpc"]) {
        const path = "docs/" + service + ".rs";
        const data = project.get(path);
        if (!data) throw Error("Missing API documentation " + path);
        const schema = await readFile(join(output,"schema",service + ".json"));
        const bytes = await generateDocs(schema, [{ path, language: "rust", data }]);
        const doc = await readDocs(bytes, schema);
        const api: Api = JSON.parse(new TextDecoder().decode(schema)).schema;
        const names = (object: object) => Object.keys(object).sort();
        assert.deepEqual(names(doc.actions), names(api.actions));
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
