// pql-cli.mts: ONE query of a service that takes compiled queries (pql) only, asked from Node as the Supervisor's
// host asks it (packages/user/Supervisor/ui/src/host/pql.ts): the service's `/pql-schema` is loaded, the GraphQL
// text compiled with psio's own compiler (external/psio/js), posted to `/pql`, and the pssz answer written as the
// JSON of a GraphQL answer on stdout.
//
//   node --experimental-transform-types --no-warnings pql-cli.mts <origin of the service> '<query text>' [bearer token]
//
// (psio/js is TypeScript sources with `.js` import names: the hook below reads them where they are; nothing is built
// or copied. `stage-b.mts` runs this file as a child process, because the flag is the process's.)
import process from "node:process";
type Numeric = bigint | {value: bigint | string};
interface NumberCodec { toText(value: Numeric): string; fromText(text: string): {value: bigint} }
type Options = { handlers: Record<string, NumberCodec> };
interface Prepared { request: Uint8Array<ArrayBuffer> }
interface Pql {
    loadSchema(bytes: Uint8Array): object;
    compileQuery(schema: object, query: string, options: Options): Prepared;
    readAnswer(schema: object, made: Prepared, body: Uint8Array, options: Options & {plain:true}): string;
}
import { registerHooks } from "node:module";
import { realpathSync } from "node:fs";
import * as path from "node:path";
import { pathToFileURL } from "node:url";

import { TREE } from "./platform.mts";
const PSIO = realpathSync(path.join(TREE, "external/psio/js/src/"));
const psioRoot = pathToFileURL(PSIO + path.sep).href;
registerHooks({
    resolve(spec, context, next) {
        if (context.parentURL?.startsWith(psioRoot) && spec.startsWith("./") && spec.endsWith(".js")) spec = `${spec.slice(0, -3)}.ts`;
        return next(spec, context);
    },
});
const psio: Pql = await import(path.join(PSIO, "index.ts"));
const { accountName, accountNumber }: { accountName(value: bigint): string; accountNumber(text: string): bigint } = await import(path.join(TREE, "packages/user/CommonApi/common/packages/common-lib/src/account-number.ts"));
const { methodName, methodNumber }: { methodName(value: bigint): string; methodNumber(text: string): bigint } = await import(path.join(TREE, "packages/user/Supervisor/ui/src/method-number.ts"));

const numberOf = (value: Numeric) => (typeof value === "bigint" ? value : BigInt(value.value));
const handlers: Record<string, NumberCodec> = {
    AccountNumber: { toText: (value) => accountName(numberOf(value)), fromText: (text) => ({ value: accountNumber(text) }) },
    MethodNumber: { toText: (value) => methodName(numberOf(value)), fromText: (text) => ({ value: methodNumber(text) }) },
};

const [origin, query, token] = process.argv.slice(2);
const auth: Record<string,string> = token ? { Authorization: token.startsWith("Bearer ") ? token : `Bearer ${token}` } : {};
const schemaAnswer = await fetch(`${origin}/pql-schema`, { headers: auth });
if (!schemaAnswer.ok) throw new Error(`${origin}/pql-schema: ${schemaAnswer.status}`);
const schema = psio.loadSchema(new Uint8Array(await schemaAnswer.arrayBuffer()));
const made = psio.compileQuery(schema, query, { handlers });
const answer = await fetch(`${origin}/pql`, { method: "POST", headers: { "Content-Type": "application/x-pql", ...auth }, body: made.request });
if (!answer.ok) throw new Error(`${origin}/pql: ${answer.status} ${(await answer.text()).slice(0, 300)}`);
process.stdout.write(psio.readAnswer(schema, made, new Uint8Array(await answer.arrayBuffer()), { handlers, plain: true }));
