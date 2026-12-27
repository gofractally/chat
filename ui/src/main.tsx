// Chat's page: a view of the chat app's client plugin (./plugin.ts) and of
// nothing else. What is wired here, once: the plugin, where the account's
// chat seed is kept (the vault's seal and the account's Files:
// ./identity.ts), the carriers' module (./rtc), and the addresses.
import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { createBrowserRouter } from "../vendor/router.mjs";

import { account, clientPlugin, dock, onlyInHome } from "@psibase/common-lib";

import { App, routes } from "./app";
import { vaultSeedStore } from "./identity";
import { project, type Calls, type Signals } from "./page";
import { supervisorPeer } from "./supervisor-peer";
import { supervisedRtc } from "./rtc/supervised";

import "./chat.css";

// (The person's Dark / Auto / Light is applied by common-lib's `preferences`, from the page's first script on
// (`/common/preferences.js` in index.html) and whenever it changes: the scheme's class on the root, which chat.css
// has both palettes for. Nothing here chooses a scheme or keeps one.)

// CHAT IS USED IN HOME, NEVER AT ITS OWN ADDRESS (common-lib `onlyInHome`, the one hand-over every app makes): at
// the top of its tab this page hands the tab to Home with Chat open at the same place, and does nothing else. No
// plugin is made, nothing is drawn, nobody is asked.
const start = () => {
    // INSIDE THE DOCK this page acts as the dock's account, through the dock's one supervisor. Its own host's session
    // may be another account's: the account module asks this host once and tells the dock (as Forum's main.tsx says).
    void account.ready;

    // This page's own app's client plugin: nothing here names a service.
    const wire = clientPlugin<Calls, Signals>({ transport: "pssz", bytes: "binary" });
    const plugin = { ...wire, ...project(wire) };

    const router = createBrowserRouter(routes);
    const rtc = supervisedRtc(plugin, supervisorPeer(undefined, dock), {
        ice: () => dock.peer.iceServers(),
        openRoom: (name) => void router.navigate("/rooms/" + encodeURIComponent(name)),
    });
    // The dock names a place in this app (its Back, a link from another app): the page goes there itself.
    dock.onRoute((path) => void router.navigate(path));

    /** The seed's store of each account, made once: `App` asks at each check. */
    const stores = new Map<string, ReturnType<typeof vaultSeedStore>>();
    const seeds = (user: string) => {
        let store = stores.get(user);
        if (!store) stores.set(user, (store = vaultSeedStore(plugin, plugin, user)));
        return store;
    };

    createRoot(document.getElementById("root")!).render(
        <StrictMode>
            <App
                plugin={plugin}
                rtc={rtc}
                router={router}
                seeds={seeds}
                onProceed={(hop) => plugin.proceed({ hop })}
            />
        </StrictMode>,
    );
};

if (!onlyInHome()) start();
