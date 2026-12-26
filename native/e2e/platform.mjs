// Optional full-platform fixtures, separate from the in-editor tests.
import { resolve } from "node:path";
import { pathToFileURL } from "node:url";
if (!process.env.PSIBASE_ROOT) throw Error("Set PSIBASE_ROOT to the pinned Psibase checkout for Home E2E fixtures.");
export const TREE = resolve(process.env.PSIBASE_ROOT);
export const fixture = name => import(pathToFileURL(resolve(TREE,"packages/user",name)).href);
