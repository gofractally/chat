import { dock } from "@psibase/common-lib";
import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { ArrowLeft, CornerUpLeft, X, MessageCircle, RefreshCw, SendHorizontal, ShieldAlert } from "../../vendor/icons.mjs";
import { Link, useLocation, useParams } from "../../vendor/router.mjs";

import { ChatPeople, BlockedAccounts, PersonActions, usePeople } from "../components/people-actions";
import { REACTIONS } from "../components/message";
import { Account } from "../components/account";
import { Face } from "../components/face";
import { MessageField } from "../components/fields";
import { clock, dayKey, dayName, timeGap } from "../lib/format";
import { growToFit } from "../lib/grow";
import { appTitle, liveRoom, roomPage, roomQuery, validRoom, type Post, type PublicPage } from "../lib/public-room";
import { type ChatPlugin, why } from "../plugin";

const back = <Link to="/" className="room-back" data-testid="room-back"><ArrowLeft aria-hidden />Chats</Link>;

export function PublicRoom({ plugin }: { plugin: ChatPlugin }) {
    const { owner = "", room = "" } = useParams();
    const [state, setState] = useState(() => plugin.state());
    useEffect(() => plugin.onState(setState), [plugin]);

    if (!validRoom(owner, room)) return <main className="chat room">
        <header className="conv-head">{back}</header>
        <div className="room-empty"><h1>Check the room link</h1><p>Open the room again from the app that shared it.</p></div>
    </main>;
    if (state.status === "starting") return <p role="status" className="room-empty">Connecting to Chat…</p>;
    // Replace the whole screen, including its draft, for every account,
    // session or room change. In-flight callbacks belong to the old screen.
    return <ChatPeople key={[state.session, state.user].join("/")} plugin={plugin} user={state.user}>
        <Room key={[owner, room].join("/")} plugin={plugin} user={state.user} owner={owner} room={room} />
    </ChatPeople>;
}

type RoomProps = { plugin: ChatPlugin; user: string; owner: string; room: string };
type Menu = { id: bigint; button: HTMLButtonElement };

function itemFor(owner: string, room: string, id: bigint) {
    return "rooms/" + owner + "/" + room + "#post-" + id;
}

function Room({ plugin, user, owner, room }: RoomProps) {
    const [snapshot, setPage] = useState<PublicPage>();
    const { blocked } = usePeople();
    const page = useMemo(() => snapshot && blocked.size ? {
        ...snapshot,
        messages: snapshot.messages.filter(post => !blocked.has(post[1])),
    } : snapshot, [snapshot, blocked]);
    const byId = useMemo(() => new Map(page?.messages.map(post => [post[0], post])), [page]);
    const [reply, setReply] = useState<bigint>();
    const [pending, setPending] = useState(false);
    const [title, setTitle] = useState("");
    const [disconnected, setDisconnected] = useState(false);
    const [attempt, setAttempt] = useState(0);
    const [followed, setFollowed] = useState(false);
    const [menu, setMenu] = useState<Menu>();
    const [notice, setNotice] = useState("");
    const [links, setLinks] = useState("");
    const feed = useRef<Awaited<ReturnType<typeof liveRoom>> | undefined>(undefined);
    const fallback = useRef(false);
    fallback.current = !followed || disconnected;
    const live = !!user && !!snapshot?.exists && !snapshot.closed;
    useEffect(() => {
        if (!live) return;
        let active = true, next = 0;
        const status = (text: string) => { if (active) setLinks(text); };
        void liveRoom(owner, room, status, () => {
            if (!active || !fallback.current || Date.now() < next) return;
            next = Date.now() + 10000;
            setAttempt(n => n + 1);
        }).then(link => {
            if (active) feed.current = link;
            else link.close();
        }).catch(() => status("Peer updates offline"));
        return () => {
            active = false;
            feed.current?.close();
            feed.current = undefined;
        };
    }, [live, owner, room, user]);
    useEffect(() => {
        if (!snapshot) return;
        let tip = 0n, mine = false;
        for (const [id, author] of snapshot.messages)
            if (id > tip) { tip = id; mine = author === user; }
        feed.current?.seen(tip, mine);
    }, [snapshot, user]);
    const actionPost = menu && byId.get(menu.id);
    const log = useRef<HTMLDivElement>(null);
    const atEnd = useRef(true);
    const { hash } = useLocation();
    const target = hash.startsWith("#post-") ? hash.slice(1) : "";
    const linked = useRef<HTMLLIElement>(null);
    const found = !!target && !!page?.messages.some(([id]) => "post-" + id === target);

    useEffect(() => {
        if (!notice) return;
        const timer = setTimeout(() => setNotice(""), 3000);
        return () => clearTimeout(timer);
    }, [notice]);

    // A new post can replace the last avatar in a group. Never move the
    // menu to a different message, even if it has the same author.
    useLayoutEffect(() => {
        if (menu && (!actionPost || !menu.button.isConnected)) setMenu(undefined);
    }, [menu, actionPost]);
    const closeMenu = useCallback(() => setMenu(undefined), []);
    useEffect(closeMenu, [closeMenu, target]);

    function actions(id: bigint, button: HTMLButtonElement) {
        setNotice("");
        setMenu(current => current?.button === button ? undefined : { id, button });
    }

    useEffect(() => {
        const request = new AbortController();
        void appTitle(owner, request.signal).then(name => {
            if (name && !request.signal.aborted) setTitle(name);
        }).catch(() => undefined);
        return () => request.abort();
    }, [owner]);

    useEffect(() => {
        let active = true;
        setDisconnected(false);
        setFollowed(false);
        const ended = () => { if (active) setDisconnected(true); };
        try {
            const stop = plugin.live(roomQuery(owner, room), item => {
                if (!active || plugin.state().user !== user) return;
                try {
                    setPage(roomPage(item.answer));
                    setFollowed(!!item.followed);
                    setDisconnected(false);
                } catch { ended(); }
            }, ended);
            return () => { active = false; stop(); };
        } catch { ended(); }
    }, [plugin, owner, room, user, attempt]);

    // Follow a permalink once, after the first snapshot containing its exact
    // u64 ID. Later updates must not pull focus away from a reply in progress.
    useLayoutEffect(() => {
        if (!target) atEnd.current = true;
        if (found && linked.current) {
            atEnd.current = false;
            linked.current.focus({ preventScroll: true });
            linked.current.scrollIntoView({ block: "center" });
        }
    }, [target, found]);

    useLayoutEffect(() => {
        if (atEnd.current && log.current) log.current.scrollTop = log.current.scrollHeight;
    }, [page, target]);

    const label = room[0].toUpperCase() + room.slice(1).replaceAll("-", " ");
    const refresh = () => setAttempt(n => n + 1);
    const openApp = () => dock.open(owner, "/");
    // The view bridge takes decimal text for u64 arguments. PSIO encodes the
    // target as an exact 64-bit integer for the plugin, even above 2^53.
    const canWrite = !!user && !!page?.exists && !page.closed;
    const canReact = canWrite && !disconnected && !pending;
    async function react(id: bigint, emoji: number) {
        if (!canReact) return;
        setPending(true);
        try {
            await plugin.callAs(user, "react_in_room", { owner, room, target: String(id), emoji });
            if (!followed) refresh();
        } catch (err) { setNotice(why(err)); }
        finally { setPending(false); }
    }
    return <main className="chat room" data-testid="public-room">
        <header className="conv-head">
            {back}
            <div className="conv-who">
                <h1 className="conv-title">{label}</h1>
                <button className="room-app" type="button" onClick={openApp} title={"Open @" + owner}>
                    {title && <><bdi>{title}</bdi> · </>}<Account name={owner} />
                </button>
            </div>
            <BlockedAccounts />
            <span className="badge">Public{live && links ? " · " + links : ""}</span>
            {!followed && !disconnected && page && <button type="button" className="icon-btn" onClick={refresh} aria-label="Refresh room">
                <RefreshCw aria-hidden />
            </button>}
        </header>
        {disconnected && <div className="room-offline" role="alert">
            Room updates paused. <button type="button" className="btn" onClick={refresh}>Retry</button>
        </div>}
        {page && target && !found && <p role="status" className="muted center pad" data-testid="room-unavailable">
            {snapshot?.messages.some(([id]) => "post-" + id === target)
                ? "This message is from a blocked account." : "This message isn’t in the room’s recent history."}
        </p>}
        <div className="log" ref={log} onScroll={e => {
            const box = e.currentTarget;
            atEnd.current = box.scrollHeight - box.scrollTop - box.clientHeight < 48;
        }}>
            {!page && !disconnected && <p className="room-empty" role="status">Loading messages…</p>}
            {snapshot && snapshot.messages.length > 0 && !page?.messages.length && <p className="room-empty">Messages from blocked accounts are hidden.</p>}
            {page && snapshot?.messages.length === 0 && <div className="room-empty" data-testid="room-empty">
                <MessageCircle aria-hidden />
                <h2>{page.closed ? "This room is closed" : page.exists ? "No messages yet" : "This room hasn’t started yet"}</h2>
                {!page.closed && !page.exists && <>
                    <p>The first public post in <bdi>{title || owner}</bdi> opens this room.</p>
                    <button type="button" className="btn" onClick={openApp}>Open {title || "@" + owner}</button>
                </>}
            </div>}
            <ol className="thread" role="log" aria-label="Public messages" aria-relevant="additions">
                {page?.messages.map(([id, author, via, sent, text, parent, votes], index) => {
                    const at = sent * 1000;
                    const mine = user === author;
                    const post = "post-" + id;
                    const selected = target === post;
                    const item = itemFor(owner, room, id);
                    const previous = page.messages[index - 1];
                    const next = page.messages[index + 1];
                    const newDay = !previous || dayKey(previous[3] * 1000) !== dayKey(at);
                    const gap = !!previous && timeGap(previous[3] * 1000, at);
                    const first = newDay || gap || previous[1] !== author;
                    const last = !next || next[1] !== author || timeGap(at, next[3] * 1000) || dayKey(next[3] * 1000) !== dayKey(at);
                    const heading = first || previous[2] !== via;
                    const open = menu?.id === id;
                    const time = clock(at);
                    const quoted = byId.get(parent);
                    const counts = new Map<number, number>();
                    for (const [actor, choice] of votes) {
                        if (!blocked.has(actor)) counts.set(choice, (counts.get(choice) || 0) + 1);
                    }
                    const myVote = votes.find(([actor]) => actor === user)?.[1];
                    const label = "Actions for @" + author + " at " + time + ", message " + id;
                    return <li key={String(id)} id={post} data-testid="room-post" ref={selected ? linked : null}
                        tabIndex={-1} aria-current={selected ? "location" : undefined}
                        data-actions={open || undefined}>
                        {(newDay || gap) && <div className="day"><span>
                            {newDay && dayName(at)}{gap && <time>{newDay ? " · " : ""}{time}</time>}
                        </span></div>}
                        <div className={"room-line" + (mine ? " own" : "") + (first ? " first" : "") + (last ? " last" : "")}>
                            {last && <button type="button" className="room-avatar" data-testid="room-avatar"
                                aria-haspopup="menu" aria-expanded={open} aria-label={label}
                                onClick={e => actions(id, e.currentTarget)}>
                                <Face account={author} size={36} />
                            </button>}
                            <div className="room-post" onClick={e => {
                                if ((e.target as Element).closest("button, a, .civility-caption") || window.getSelection()?.isCollapsed === false) return;
                                e.currentTarget.querySelector<HTMLButtonElement>(".room-time")?.click();
                            }}>
                                <div className="room-credit">
                                    <div className={heading ? "room-sender" : "room-sender continued"}>
                                        <Account name={author} />
                                        {via !== owner && <span title={"@" + via}>via <bdi>{via}</bdi></span>}
                                    </div>
                                    <button type="button" className="room-time" data-testid="room-time"
                                        aria-haspopup="menu" aria-expanded={open} aria-label={label}
                                        onClick={e => actions(id, e.currentTarget)}>
                                        {selected && <time dateTime={new Date(at).toISOString()}>{time}</time>}
                                    </button>
                                </div>
                                <div className="room-body">
                                    {parent !== 0n && (quoted ? <button type="button" className="room-quote" data-testid="room-quote"
                                        onClick={() => {
                                            const el = document.getElementById("post-" + parent);
                                            el?.focus({ preventScroll: true });
                                            el?.scrollIntoView({ block: "center" });
                                        }}>
                                        <strong><Account name={quoted[1]} /></strong>
                                        <span data-civility="preview" data-civ-author={quoted[1]} dir="auto">{quoted[4]}</span>
                                    </button> : <span className="room-quote">Original message unavailable</span>)}
                                    <p className="bubble text" dir="auto" data-civility="message" data-civ-author={author}
                                        data-civ-item={mine ? "" : item} data-civ-menu={mine ? "none" : "true"}
                                        data-civ-link={mine || owner.startsWith("#") ? undefined : "/" + item}>{text}</p>
                                    {!!counts.size && <div className="room-reactions">
                                        {REACTIONS.map((emoji, i) => counts.has(i + 1) && <button type="button" key={emoji}
                                            data-testid="room-reaction" aria-pressed={myVote === i + 1} disabled={!canReact}
                                            aria-label={emoji + " " + counts.get(i + 1) + (myVote === i + 1 ? ", remove" : ", react")}
                                            onClick={() => void react(id, myVote === i + 1 ? 0 : i + 1)}>
                                            {emoji} {counts.get(i + 1)}
                                        </button>)}
                                    </div>}
                                </div>
                            </div>
                        </div>
                    </li>;
                })}
            </ol>
        </div>
        {menu && actionPost && <MessageMenu key={String(menu.id)} button={menu.button} post={actionPost}
            canWrite={canWrite && !disconnected} reply={() => setReply(actionPost[0])}
            react={canReact ? emoji => void react(actionPost[0], emoji) : undefined}
            owner={owner} room={room} user={user} close={closeMenu} notify={setNotice} />}
        {notice && <p role="status" className="room-notice">{notice}</p>}
        {page?.closed && !!page.messages.length && <p className="muted center pad">This room is closed.</p>}
        {page?.exists && !page.closed && !user && <p className="muted center pad">Sign in to Home to post.</p>}
        {canWrite && <RoomComposer plugin={plugin} user={user} owner={owner} room={room} paused={disconnected}
            reply={reply} parent={reply === undefined ? undefined : byId.get(reply)} cancel={() => setReply(undefined)}
            posted={() => {
                setReply(undefined);
                atEnd.current = true;
                if (!followed) refresh();
            }} />}
    </main>;
}

type MenuProps = Pick<RoomProps, "owner" | "room" | "user"> & {
    canWrite: boolean; reply: () => void; react?: (emoji: number) => void;
    post: Post; button: HTMLButtonElement; close: () => void; notify: (message: string) => void;
};

function MessageMenu({ owner, room, user, post: [id, author, , sent, , , votes], button, close, notify, canWrite, reply, react }: MenuProps) {
    const panel = useRef<HTMLDivElement>(null);
    const avatar = button.classList.contains("room-avatar");
    const mine = votes.find(([actor]) => actor === user)?.[1];
    const item = itemFor(owner, room, id);
    const path = owner.startsWith("#") ? undefined : "/" + item;
    const context = "@" + author + " · " + clock(sent * 1000);
    useLayoutEffect(() => {
        const el = panel.current!;
        const place = () => {
            const anchor = (button.closest(".room-post") || button).getBoundingClientRect();
            if (anchor.bottom < 0 || anchor.top > window.innerHeight) { close(); return; }
            const vv = window.visualViewport;
            const x = (vv?.offsetLeft ?? 0) + 8, y = (vv?.offsetTop ?? 0) + 8;
            const width = (vv?.width ?? window.innerWidth) - 16;
            const height = (vv?.height ?? window.innerHeight) - 16;
            el.style.maxWidth = width + "px";
            el.style.maxHeight = height + "px";
            const top = anchor.top - el.offsetHeight - 6;
            el.style.top = Math.max(y, Math.min(top < y ? anchor.bottom + 6 : top, y + height - el.offsetHeight)) + "px";
            el.style.left = Math.max(x, Math.min(anchor.left, x + width - el.offsetWidth)) + "px";
        };
        const outside = (e: Event) => {
            const node = e.target as Node;
            if (!el.contains(node) && !button.contains(node)) close();
        };
        place();
        el.querySelector("button")?.focus({ preventScroll: true });
        document.addEventListener("pointerdown", outside, true);
        document.addEventListener("focusin", outside);
        document.addEventListener("scroll", place, true);
        window.addEventListener("resize", place);
        window.visualViewport?.addEventListener("resize", place);
        window.visualViewport?.addEventListener("scroll", place);
        return () => {
            document.removeEventListener("pointerdown", outside, true);
            document.removeEventListener("focusin", outside);
            document.removeEventListener("scroll", place, true);
            window.removeEventListener("resize", place);
            window.visualViewport?.removeEventListener("resize", place);
            window.visualViewport?.removeEventListener("scroll", place);
        };
    }, [button, close]);

    function dismiss() {
        close();
        button.focus({ preventScroll: true });
    }
    async function report() {
        dismiss();
        try {
            if (window.Civility) {
                await window.Civility.report({ author, scope: "message", item, path });
                return;
            }
        } catch { /* Keep the signed post intact if the service is unavailable. */ }
        notify("Couldn’t open Civility. Try again.");
    }
    async function copy() {
        dismiss();
        try {
            const link = path ?? "/" + itemFor(encodeURIComponent(owner), room, id);
            await navigator.clipboard.writeText(new URL(link, location.origin).href);
            notify("Link copied");
        } catch { notify("Couldn’t copy the link."); }
    }

    return <div className={avatar ? "room-menu" : "room-menu message-menu"} ref={panel} role="menu" aria-label={"Message actions for " + context}
        onKeyDown={e => {
            if (e.key === "Tab") { dismiss(); return; }
            if (e.key === "Escape") { e.preventDefault(); dismiss(); return; }
            const list = Array.from(e.currentTarget.querySelectorAll("button"));
            const at = list.indexOf(e.target as HTMLButtonElement);
            const to = (e.key === "ArrowDown" || e.key === "ArrowRight") ? at + 1 : (e.key === "ArrowUp" || e.key === "ArrowLeft") ? at - 1 :
                e.key === "Home" ? 0 : e.key === "End" ? list.length - 1 : undefined;
            if (to !== undefined) {
                e.preventDefault();
                list[(to + list.length) % list.length].focus();
            }
        }}>
        <p aria-hidden="true">{context}</p>
        {!avatar && canWrite && <>
            {react && <div className="room-pick" role="group" aria-label="Public reactions">
                {REACTIONS.map((emoji, i) => <button key={emoji} type="button" role="menuitemradio" tabIndex={-1}
                    data-testid="room-emoji" aria-checked={mine === i + 1}
                    aria-label={mine === i + 1 ? "Remove " + emoji : "React " + emoji}
                    onClick={() => { dismiss(); react(mine === i + 1 ? 0 : i + 1); }}>{emoji}</button>)}
            </div>}
            <button type="button" role="menuitem" tabIndex={-1} data-testid="room-reply" onClick={() => { dismiss(); reply(); }}>
                <CornerUpLeft aria-hidden />Reply
            </button>
        </>}
        <button type="button" role="menuitem" tabIndex={-1} data-testid="room-copy-link" onClick={copy}>
            <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M10 14l4-4m-3-3 2-2a4.25 4.25 0 0 1 6 6l-3 3a4.25 4.25 0 0 1-6 0m4-4a4.25 4.25 0 0 0-6 0l-3 3a4.25 4.25 0 0 0 6 6l2-2"/></svg>
            Copy link
        </button>
        {avatar && <PersonActions account={author} close={dismiss} menu />}
        {user !== author && <button type="button" role="menuitem" tabIndex={-1} data-testid="room-report" onClick={report}>
            <ShieldAlert aria-hidden />Report
        </button>}
    </div>;
}

function RoomComposer({ plugin, user, owner, room, paused, posted, reply, parent, cancel }: RoomProps & {
    paused: boolean; posted: () => void; reply?: bigint; parent?: Post; cancel: () => void;
}) {
    const [draft, setDraft] = useState("");
    const [sending, setSending] = useState(false);
    const [error, setError] = useState("");
    const input = useRef<HTMLTextAreaElement>(null);
    useLayoutEffect(() => {
        if (input.current) growToFit(input.current, getComputedStyle(input.current));
    }, [draft]);
    useEffect(() => {
        if (reply !== undefined) input.current?.focus();
        setError("");
    }, [reply]);
    const text = draft.trim();
    const length = new TextEncoder().encode(text).length;
    const invalid = length > 240 ? "Shorten your message to 240 bytes." :
        /[\p{Cc}\u2028-\u202e\u2066-\u2069]/u.test(text) ? "Keep your message on one line." : "";
    const disabled = paused || sending || !text || !!invalid || (reply !== undefined && !parent);
    const send = async () => {
        if (disabled) return;
        setSending(true);
        setError("");
        try {
            if (reply !== undefined) await plugin.callAs(user, "reply_to_room", { owner, room, target: String(reply), text });
            else await plugin.callAs(user, "post_to_room", { owner, room, text });
            setDraft("");
            posted();
        } catch (e) {
            setError(why(e));
        } finally {
            setSending(false);
            input.current?.focus();
        }
    };

    return <div className="composer">
        {reply !== undefined && <div className="room-answer" data-testid="replying-to">
            <div className="room-quote">{parent ? <>
                <strong>Reply to <Account name={parent[1]} /></strong>
                <span data-civility="preview" data-civ-author={parent[1]} dir="auto">{parent[4]}</span>
            </> : "Original message unavailable. Cancel the reply to post separately."}</div>
            <button type="button" className="icon-btn" aria-label="Cancel reply" data-testid="cancel-room-reply"
                disabled={sending} onClick={cancel}><X aria-hidden /></button>
        </div>}
        {(invalid || error) && <p role="alert" className="error">{invalid || error}</p>}
        <div className="composer-line">
            <MessageField words="Public message" data-testid="room-input" ref={input} rows={1} value={draft}
                enterKeyHint="send" readOnly={sending} aria-describedby="room-disclosure"
                onChange={e => { setDraft(e.target.value); setError(""); }}
                onKeyDown={e => {
                    if (e.key === "Enter" && !e.nativeEvent.isComposing) {
                        e.preventDefault();
                        void send();
                    }
                }} />
            <button type="button" className="icon-btn send" data-testid="room-send" disabled={disabled}
                aria-label="Post publicly" onClick={() => void send()}><SendHorizontal aria-hidden /></button>
        </div>
        <p className="small muted" id="room-disclosure">Posting as <Account name={user} />. Public posts stay on chain.</p>
    </div>;
}
