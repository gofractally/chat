import { dock } from "@psibase/common-lib";
import { createContext, type ReactNode, useContext, useEffect, useRef, useState } from "react";
// @ts-ignore Pinned PSIO runtime.
import { PsszSchema } from "../../psio/pssz.js";
import { accountPattern } from "../lib/portrait";
import { type ChatPlugin, why } from "../plugin";
import { Account } from "./account";

const accounts = new PsszSchema({
    u8: { Int: { bits: 8, isSigned: false } },
    text: { Custom: { id: "utf8", type: { List: "u8" } } },
}).type({ List: "text" });
const query = new TextEncoder().encode("CB01");

type People = {
    user: string;
    blocked: ReadonlySet<string>;
    add: (account: string) => void;
    confirm: (account: string) => void;
    manage: () => void;
};
const Context = createContext<People | null>(null);
export function usePeople() {
    const value = useContext(Context);
    if (!value) throw Error("Missing Chat people provider");
    return value;
}

// One local subscription for the whole Chat screen, including the inbox.
// No per-message lookups and no disclosure of the user's Contacts list.
export function ChatPeople({ plugin, user, children }: { plugin: ChatPlugin; user: string; children: ReactNode }) {
    const [blocked, update] = useState<Set<string> | null>(() => user ? null : new Set());
    const [failed, fail] = useState(false);
    const [retry, again] = useState(0);
    const [dialog, show] = useState<string | null>(null); // "" opens the list
    const [busy, saving] = useState(false);
    const [error, warn] = useState("");
    const [notice, notify] = useState("");
    const sheet = useRef<HTMLDialogElement>(null);
    useEffect(() => {
        if (!user) return;
        let watching = true;
        const ended = () => { if (watching) fail(true); };
        const timer = setTimeout(ended, 12000);
        let stop: (() => void) | undefined;
        try {
            stop = plugin.live(query, ({ answer }) => {
                if (!watching || plugin.state().user !== user) return;
                clearTimeout(timer);
                try {
                    const list = accounts.decode(answer) as string[];
                    if (!list.every(name => accountPattern.test(name))) throw Error();
                    update(new Set(list));
                    fail(false);
                } catch { ended(); }
            }, ended);
        } catch { ended(); }
        return () => { watching = false; clearTimeout(timer); stop?.(); };
    }, [plugin, user, retry]);
    useEffect(() => {
        if (!notice) return;
        const timer = setTimeout(() => notify(""), 3200);
        return () => clearTimeout(timer);
    }, [notice]);
    useEffect(() => {
        if (dialog !== null) sheet.current?.showModal();
    }, [dialog]);
    if (failed) return <div className="room-empty" role="alert">
        <p>Couldn’t load blocked accounts.</p>
        <button type="button" className="btn" onClick={() => { fail(false); again(n => n + 1); }}>Retry</button>
    </div>;
    if (!blocked) return <p className="room-empty" role="status">Opening Chat…</p>;
    const allowed = (account: string) =>
        !!user && user !== account && accountPattern.test(account) && plugin.state().user === user;
    async function add(account: string) {
        if (!allowed(account)) return;
        notify("");
        try {
            const added = await plugin.callAs(user, "suggest_contact", { account });
            if (added) notify("@" + account + " is in Contacts");
        } catch (e) {
            if (!why(e).includes("declined")) notify("Couldn’t add this contact. Try again in Contacts.");
        }
    }
    async function change(account: string, block: boolean) {
        if (!allowed(account) || busy) return;
        saving(true);
        warn("");
        try {
            if (!await plugin.callAs(user, "set_chat_block", { account, blocked: block })) throw Error();
            show(null);
            notify("@" + account + (block ? " blocked in Chat" : " unblocked"));
        } catch { warn("Couldn’t save this change. Try again."); }
        finally { saving(false); }
    }
    const confirm = (account: string) => { warn(""); show(account); };
    return <Context.Provider value={{ user, blocked, add, confirm, manage: () => confirm("") }}>
        {children}
        {notice && <p role="status" className="room-notice person-notice">{notice}</p>}
        {dialog !== null && <dialog ref={sheet} className="people-sheet" aria-labelledby="people-title"
            onCancel={event => { event.preventDefault(); if (!busy) show(null); }}>
            {dialog ? <>
                <h2 id="people-title">Block <Account name={dialog} />?</h2>
                <p>Chat will hide their messages and stop incoming calls from them on this device. You can unblock them in Chats.</p>
            </> : <>
                <h2 id="people-title">Blocked in Chat</h2>
                <p>These accounts are blocked on this device.</p>
                {[...blocked].sort().map(account => <div key={account} className="people-row">
                    <Account name={account} />
                    <button type="button" className="btn" data-testid="person-unblock" disabled={busy}
                        aria-label={"Unblock @" + account} onClick={() => void change(account, false)}>Unblock</button>
                </div>)}
            </>}
            {error && <p role="alert" className="error">{error}</p>}
            <div className="people-buttons">
                <button type="button" className="btn" disabled={busy} onClick={() => show(null)}>{dialog ? "Cancel" : "Done"}</button>
                {dialog && <button type="button" className="btn danger" data-testid="confirm-block" disabled={busy}
                    onClick={() => void change(dialog, true)}>Block</button>}
            </div>
        </dialog>}
    </Context.Provider>;
}

export function BlockedAccounts() {
    const { blocked, manage } = usePeople();
    return blocked.size ? <button type="button" className="icon-btn" aria-label="Blocked accounts" title="Blocked accounts"
        data-testid="blocked-accounts" onClick={manage}><BlockIcon /></button> : null;
}

const BlockIcon = () => <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" aria-hidden="true">
    <circle cx="12" cy="12" r="9" /><path d="M6 6l12 12" />
</svg>;

// Open Profiles by canonical account only. Contacts shows its own approval
// sheet and handles already-saved contacts without exposing membership.
export function PersonActions({ account, close, menu = false }: { account: string; close: () => void; menu?: boolean }) {
    const { user, add, confirm } = usePeople();
    if (!accountPattern.test(account)) return null;
    const props = menu ? { role: "menuitem", tabIndex: -1 } : { className: "btn" };
    return <>
        <button type="button" {...props} data-testid="person-profile" onClick={() => {
            close();
            dock.open("profiles", "/?account=" + encodeURIComponent(account));
        }}>
            <svg viewBox="0 0 24 24" aria-hidden="true"><circle cx="12" cy="8" r="4" /><path d="M4 21v-1a6 6 0 0 1 6-6h4a6 6 0 0 1 6 6v1" /></svg>
            View Profile
        </button>
        {user && user !== account && <>
            <button type="button" {...props} data-testid="person-add" onClick={() => { close(); add(account); }}>
                <svg viewBox="0 0 24 24" aria-hidden="true"><circle cx="9" cy="8" r="4" /><path d="M2 21v-1a6 6 0 0 1 6-6h2a6 6 0 0 1 6 6v1m3-14v6m-3-3h6" /></svg>
                Add to Contacts
            </button>
            <button type="button" {...props} data-testid="person-block" onClick={() => { close(); confirm(account); }}>
                <BlockIcon />Block
            </button>
        </>}
    </>;
}
