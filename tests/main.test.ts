// The page's entry (main.tsx), read as text: it cannot be loaded without a browser.
import { suite } from "./spec";
const { describe, expect, it } = suite("main");

import main from "../ui/src/main.tsx?raw";
import markup from "../site/index.html?raw";
import manifest from "../app.toml?raw";
/** What runs when the file is loaded: every line that begins a statement at the left margin, imports and comments apart. */
const atLoad = main.split("\n").filter((line) => /^\S/.test(line) && !/^(import |\/\/|\}|\);)/.test(line));

describe("Chat is used in Home, never at its own address", () => {
    it("NOTHING RUNS AT LOAD but the hand-over's question: the plugin, the peer, the router and the first picture are all inside `start`", () => {
        expect(atLoad).toEqual(["const start = () => {", "if (!onlyInHome()) start();"]);
        expect(main).toMatch(/import \{[^}]*\bonlyInHome\b[^}]*\} from "@psibase\/common-lib";/);
    });
    it("the page has no sign-in of its own: it leaves for no sign-in page and asks whether it owns the tab nowhere", () => {
        expect(main).not.toMatch(/switchTo|signIn|ownsTab|onSignIn/);
    });
});

describe("Direct links to Chat rooms", () => {
    it("loads the generated script and style from Chat's root on a nested route", () => {
        const doc = new DOMParser().parseFromString(markup, "text/html");
        const base = doc.querySelector("base")?.getAttribute("href");
        expect(base).toBe("/");
        expect(manifest).toMatch(/\[pages\.policy\][^\[]*\bbase-uri\s*=\s*"'self'"/);
        const room = new URL("https://chat.example/rooms/oply/lobby");
        for (const file of ["app.js", "app.css"]) {
            expect(new URL("./" + file, new URL(base!, room)).href).toBe(room.origin + "/" + file);
        }
    });
});
