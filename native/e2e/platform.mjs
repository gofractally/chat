// Standalone checkouts name their platform explicitly. The Psibase submodule
// can also use its enclosing workspace when launched through the e2e link.
import { dirname, resolve } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const root = resolve(here, "../../../../../..");
const embedded = here === resolve(root, "packages/user/Chat/app/native/e2e");
if (!process.env.PSIBASE_ROOT && !embedded) throw Error("Set PSIBASE_ROOT to the pinned Psibase checkout for Home E2E fixtures.");
export const TREE = process.env.PSIBASE_ROOT ? resolve(process.env.PSIBASE_ROOT) : root;
export const fixture = name => import(pathToFileURL(resolve(TREE, "packages/user", name)).href);
