// A Chat identity is one PSSZ [u8; 32]. The page never serializes the seed
// as text. Vault binds the sealed identity to this app, account and file.
// A missing file permits setup. A malformed file must never trigger setup.
import { type ChatPlugin, type Status, why } from "./plugin";

/** The app's name in the account's files, and the file's: `@<account>/apps/chat/identity`. */
export const APP = "chat";
export const SEED_FILE = "identity";

const SEED_BYTES = 32;

/** What the file says. `none`: there is no file, or it holds no seed. `locked`: the vault is locked in this browser. */
export type SeedRead = { kind: "seed"; seed: Uint8Array } | { kind: "none" } | { kind: "locked" } | { kind: "unreadable"; text: string };

/**
 * Another app (Files) needs the person's word before the file can be written: its sentence, and what one button
 * hands back (`hop`). IN THE DOCK there is no hop (""): the dock itself showed Files' question over this page and
 * the call waited; the refusal comes when the person put the question off ("Not now"), and asking again shows it
 * again.
 */
export type Grant = { sentence: string; hop: string };

/** Why a seed was not saved. */
export class SeedNotSaved extends Error {
    constructor(
        message: string,
        readonly locked: boolean,
        readonly grant?: Grant,
    ) {
        super(message);
        this.name = "SeedNotSaved";
    }
}

export interface SeedStore {
    /** The file, read now (never from a copy on the device). Never rejects. */
    read(): Promise<SeedRead>;
    /** Seals and writes the seed. Rejects with `SeedNotSaved`. */
    save(seed: Uint8Array): Promise<void>;
}

/** Where the page stands. Everything but `ready` is a screen of its own (pages/gate.tsx). */
export type Identity =
    | { kind: "ready" }
    | { kind: "signed-out" }
    /**
     * The account has no chat key yet, and making one takes the person's press: it is saved to their files and
     * published in transactions they sign. Opening the page (at whatever address, from whatever link) starts none.
     */
    | { kind: "setup" }
    /** The vault is locked in this browser: the seed cannot be opened (or sealed). */
    | { kind: "locked" }
    /**
     * The chain has chat keys for the account that are not this device's. Nothing was published.
     * `lost`: there is no seed in the account's files at all (it is on another device, or lost), and none was made.
     */
    | { kind: "mismatch"; lost: boolean }
    /** Files asks the person once whether Chat may keep its file. */
    | { kind: "grant"; grant: Grant }
    | { kind: "error"; text: string };

type Calls = Pick<ChatPlugin, "call">;

const status = (plugin: Calls) => plugin.call("status", {});

/**
 * What one page remembers between two runs of `bootstrap` for an account: the seed it last handed to the plugin, and
 * for which seed and key version it already read the file again. (The plugin says its status changed when it is
 * unlocked, and the page then asks again: without this each run would read the file and unlock once more.)
 */
export type Memo = {
    handed?: Uint8Array;
    reread?: { seed?: Uint8Array; version: Status["key_version"] };
    /** THE PERSON PRESSED "Set up Chat": a first key may be made, saved and published. Over once it is published. */
    setup?: boolean;
};

type Random = () => Uint8Array;
const fresh: Random = () => crypto.getRandomValues(new Uint8Array(32));

/** A new seed, in the account's file BEFORE anything is done with it: a key is never used whose seed is not kept. */
const made = async (store: SeedStore, random: Random): Promise<{ seed: Uint8Array } | Identity> => {
    const seed = random();
    try {
        await store.save(seed);
        return { seed };
    } catch (e) {
        if (e instanceof SeedNotSaved && e.locked) return { kind: "locked" };
        if (e instanceof SeedNotSaved && e.grant) return { kind: "grant", grant: e.grant };
        return { kind: "error", text: `Your new chat key could not be saved to your files: ${why(e)}` };
    }
};

const unlock = async (plugin: Calls, memo: Memo, seed: Uint8Array): Promise<Status> => {
    const now = await plugin.call("unlock", { seed });
    memo.handed = seed;
    return now;
};

/**
 * FROM NOTHING TO READY, asked at each start of the page and whenever the plugin says its status changed.
 *
 *   1. `status()`. Nobody signed in: said. Unlocked already (the plugin's host outlives a reload): step 3.
 *   2. The seed: the file's. Where there is no file: if the chain has NO keys for the account
 *      (`make_seed_needed`), 32 random bytes, SAVED FIRST, then `unlock(seed)`; if the chain HAS keys, the seed
 *      is on another device or lost, and the page says so (`mismatch`, `lost`) and makes nothing.
 *   3. Published: ready. The chain has NO keys for the account: `publish_keys()`.
 *
 * NOTHING IS WRITTEN OR SIGNED WITHOUT A PRESS: saving a first seed (step 2) and publishing a first key (step 3)
 * are transactions, so each waits for the one press of the first screen (`setup`, `memo.setup`). Reading the file
 * and handing its seed to the plugin sign nothing.
 *      The chain has OTHER keys (`mismatch`: another device made a seed at the same moment and its `setKeys`
 *      landed; or the file was replaced): the file is read again ONCE and its seed tried; if the keys still
 *      differ the page says so. Nothing is ever published over other keys without the one press
 *      (`publishThisDevice`).
 */
export const bootstrap = async (plugin: Calls, store: SeedStore, memo: Memo = {}, random: Random = fresh): Promise<Identity> => {
    try {
        let now = await status(plugin);
        if (!now.user) return { kind: "signed-out" };
        if (!now.unlocked) {
            const file = await store.read();
            if (file.kind === "locked") return { kind: "locked" };
            if (file.kind === "unreadable") return { kind: "error", text: `Your chat key could not be read from your files: ${file.text}` };
            let seed: Uint8Array;
            if (file.kind === "seed") seed = file.seed;
            else {
                if (!(await plugin.call("make_seed_needed", {}))) return { kind: "mismatch", lost: true };
                if (!memo.setup) return { kind: "setup" };
                const saved = await made(store, random);
                if (!("seed" in saved)) return saved;
                seed = saved.seed;
            }
            now = await unlock(plugin, memo, seed);
            if (!now.unlocked) return { kind: "error", text: "Chat did not take this account's chat key." };
        }
        if (now.published) return { kind: "ready" };
        if (!now.mismatch) {
            if (!memo.setup) return { kind: "setup" };
            // (Refused where another device set the row in this very moment: said, and the next try finds the mismatch.)
            now = await plugin.call("publish_keys", {});
            if (now.published) {
                memo.setup = false;
                return { kind: "ready" };
            }
            if (!now.mismatch) return { kind: "error", text: "Your chat key was not published. Try again." };
        }
        // OTHER KEYS ON THE CHAIN. The file is read again, once for this seed and these keys: the seed that won is there.
        if (memo.reread && memo.reread.seed === memo.handed && memo.reread.version === now.key_version) return { kind: "mismatch", lost: false };
        const again = await store.read();
        if (again.kind === "locked") return { kind: "locked" };
        if (again.kind === "seed" && !again.seed.every((b, i) => b === memo.handed?.[i])) {
            now = await unlock(plugin, memo, again.seed);
            if (now.published) return { kind: "ready" };
        }
        memo.reread = { seed: memo.handed, version: now.key_version };
        return { kind: "mismatch", lost: false };
    } catch (e) {
        return { kind: "error", text: why(e) };
    }
};

/**
 * THE ONE PRESS of the mismatch screen: this device's chat key becomes the account's (`publish_keys`). Where the
 * device has none (`lost`), one is made and saved first.
 */
export const publishThisDevice = async (plugin: Calls, store: SeedStore, memo: Memo = {}, random: Random = fresh): Promise<Identity> => {
    try {
        if (!(await status(plugin)).unlocked) {
            const saved = await made(store, random);
            if (!("seed" in saved)) return saved;
            await unlock(plugin, memo, saved.seed);
        }
        const now = await plugin.call("publish_keys", {});
        return now.published ? { kind: "ready" } : { kind: "mismatch", lost: false };
    } catch (e) {
        return { kind: "error", text: why(e) };
    }
};

// --------------------------------------------------------------- the real store

/** The vault's two calls (common-lib `clientPlugin().seal` / `.unseal`), as the store needs them. */
export interface Vault {
    seal(name: string, bytes: Uint8Array, account: string): Promise<Uint8Array>;
    unseal(name: string, sealed: Uint8Array, account: string): Promise<Uint8Array>;
}

type Failure = { message?: unknown; code?: unknown; needs?: { app?: unknown; hop?: unknown } };

/** A `ClientPluginError`'s "another app needs the person's decision" (common-lib `needsUser`), read by its shape. */
const NEEDS_USER = "needs-user: ";
export const grantOf = (error: unknown): Grant | undefined => {
    const e = error as Failure | null;
    if (!e || typeof e.message !== "string") return undefined;
    const hop = e.needs && typeof e.needs.hop === "string" ? e.needs.hop : "";
    // (In the dock the refusal names no hop: the person was asked on the spot and did not answer.)
    if (!hop && !e.message.startsWith(NEEDS_USER)) return undefined;
    // `needs-user: <app> <id>: <the app's sentence>`: only the sentence is shown.
    const at = e.message.indexOf(": ", NEEDS_USER.length);
    return { sentence: at < 0 ? e.message : e.message.slice(at + 2), hop };
};
const lockedOf = (error: unknown) => (error as Failure | null)?.code === "locked";

export const vaultSeedStore = (plugin: Calls, vault: Vault, account: string): SeedStore => ({
    async read() {
        try {
            const bytes = await plugin.call("settings_read", {});
            if (bytes == null) return { kind: "none" };
            const seed = await vault.unseal(SEED_FILE, bytes, account);
            if (!(seed instanceof Uint8Array) || seed.length !== SEED_BYTES) throw Error("Invalid Chat identity.");
            return { kind: "seed", seed };
        } catch (e) {
            return lockedOf(e) ? { kind: "locked" } : { kind: "unreadable", text: why(e) };
        }
    },
    async save(seed) {
        try {
            if (!(seed instanceof Uint8Array) || seed.length !== SEED_BYTES) throw Error("Invalid Chat identity.");
            const bytes = await vault.seal(SEED_FILE, seed, account);
            await plugin.call("settings_write", { bytes });
        } catch (e) {
            throw new SeedNotSaved(why(e), lockedOf(e), grantOf(e));
        }
    },
});
