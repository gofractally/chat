import { type Ref, memo, useCallback, useEffect, useImperativeHandle, useLayoutEffect, useMemo, useRef, useState } from "react";
import { ArrowDown, Camera, CornerUpLeft, Download, RefreshCw, SendHorizontal, SmilePlus, X } from "../../vendor/icons.mjs";
import { useChat } from "../hooks/use-chat";
import { clock, dayKey, dayName, sizeOf } from "../lib/format";
import { growToFit } from "../lib/grow";
import { type Room, type RoomPost, ms, why } from "../plugin";
import type { RoomController, RoomView } from "../rooms/controller";
import { REACTIONS } from "../rooms/emoji";
import { IMAGE_LIMIT } from "../rooms/wire";
import { Account } from "./account";
import { RoomDetails, AuthorOptions } from "./room-details";
import { MessageField } from "./fields";

const imageTypes = ["image/jpeg", "image/png", "image/webp"];
const canSubmit = (work?: RoomView["work"]) => !work?.target || work.state === "ready";
const imageError = (size: number, mime: string) => {
    if (!imageTypes.includes(mime)) return "Choose a JPEG, PNG or WebP image.";
    if (!size || size > IMAGE_LIMIT) return "Choose an image up to 256 KiB.";
    return "";
};

const Picture = ({ blob, alt, onError, onLoad }: { blob: Blob; alt: string; onError: () => void; onLoad?: () => void }) => {
    const [url, setUrl] = useState("");
    useEffect(() => {
        const src = URL.createObjectURL(blob);
        setUrl(src);
        return () => URL.revokeObjectURL(src);
    }, [blob]);
    return url ? <img src={url} alt={alt} onError={onError} onLoad={onLoad} /> : null;
};

const RoomImage = ({ rooms, post }: { rooms: RoomController; post: RoomPost }) => {
    const [blob, setBlob] = useState<Blob>();
    const [error, setError] = useState("");
    const [busy, setBusy] = useState(false);
    const image = post.image!;
    const load = async () => {
        if (busy) return;
        setBusy(true);
        setError("");
        try {
            const data = await rooms.image(post);
            if (data.size !== image.size || (data.type && data.type !== image.mime)) throw Error("This image doesn’t match the post.");
            setBlob(data.type ? data : data.slice(0, data.size, image.mime));
        } catch (e) {
            setError(why(e));
        } finally {
            setBusy(false);
        }
    };
    if (imageError(image.size, image.mime)) return <p>Unsupported image</p>;
    return (
        <div className="room-image" data-testid="room-image">
            {blob ? (
                <button type="button" aria-label="Hide image" onClick={() => setBlob(undefined)}>
                    <Picture blob={blob} alt="Photo in this post" onError={() => { setBlob(undefined); setError("Couldn’t display this image."); }} />
                </button>
            ) : (
                <button type="button" className="btn" data-testid="load-room-image" disabled={busy} onClick={() => void load()}>
                    <Download aria-hidden /> {busy ? "Loading…" : "Load image"} · {sizeOf(image.size)}
                </button>
            )}
            {error && <p role="alert" className="small">{error}</p>}
        </div>
    );
};

type OriginalLookup = { id: string; state: "loading" | "ready" | "failed" };
const unavailable = "Original post unavailable";
const postId = (id: string) => "room-post-" + id;

const ReplyPreview = ({ post }: { post?: RoomPost }) => (
    <>
        <CornerUpLeft aria-hidden />
        <span className="reply-text">
            {post ? <><Account name={post.author} /> <bdi>{post.text.trim() || (post.image ? "Photo" : "Message")}</bdi></> : unavailable}
        </span>
    </>
);

const RoomComposer = ({ rooms, images, replyId, reply, clearReply, work, mention }: {
    mention: Ref<(author: string) => void>;
    rooms: RoomController; work?: RoomView["work"]; images: boolean; replyId?: string; reply?: RoomPost; clearReply: () => void;
}) => {
    const { narrow } = useChat();
    const [text, setText] = useState("");
    const [image, setImage] = useState<File>();
    const [ready, setReady] = useState(false);
    const [busy, setBusy] = useState(false);
    const [error, setError] = useState("");
    const file = useRef<HTMLInputElement>(null);
    const field = useRef<HTMLTextAreaElement>(null);
    // Keep typing local to the composer. The selected text (or caret) is
    // preserved by the textarea even when a menu button takes focus.
    useImperativeHandle(mention, () => author => {
        const draft = field.current;
        if (!draft || draft.readOnly) return;
        let start = draft.selectionStart;
        const end = draft.selectionEnd;
        if (/(?:^|\s)@$/.test(draft.value.slice(0, start))) --start;
        const prefix = start && !/\s/.test(draft.value[start - 1]) ? " " : "";
        const suffix = /[\s,!?;:)]/.test(draft.value[end] ?? "") ? "" : " ";
        draft.setRangeText(prefix + "@" + author + suffix, start, end, "end");
        setText(draft.value);
        draft.focus();
    }, []);
    const length = new TextEncoder().encode(text).length;
    const canSend = !busy && canSubmit(work) && (!replyId || !!reply) && length <= 2000 && (image ? images && ready : !!text.trim());
    const attach = (picked?: File) => {
        const issue = picked ? imageError(picked.size, picked.type) : "";
        setError(issue);
        setImage(issue ? undefined : picked);
        setReady(false);
    };
    useEffect(() => {
        if (image && !images) {
            attach();
            setError("Images are disabled in this room.");
        }
    }, [image, images]);
    useLayoutEffect(() => {
        if (replyId) field.current?.focus();
    }, [replyId]);
    useLayoutEffect(() => {
        if (field.current) growToFit(field.current, getComputedStyle(field.current));
    }, [text]);
    const send = async () => {
        if (!canSend) return;
        setBusy(true);
        setError("");
        try {
            await rooms.post(text, image, reply);
            clearReply();
            setText("");
            attach();
        } catch (e) {
            setError(why(e));
        } finally {
            setBusy(false);
            field.current?.focus();
        }
    };
    return (
        <div className="composer room-composer">
            {replyId && (
                <div className="reply-bar" data-testid="room-reply-preview" aria-live="polite">
                    <ReplyPreview post={reply} />
                    <button type="button" className="icon-btn" data-testid="room-reply-cancel" aria-label="Cancel reply" disabled={busy}
                        onClick={() => { clearReply(); field.current?.focus(); }}><X aria-hidden /></button>
                </div>
            )}
            {image && (
                <div className="room-preview">
                    <Picture blob={image} key={image.name + image.lastModified} alt="Image preview"
                        onLoad={() => setReady(true)}
                        onError={() => { setImage(undefined); setError("Couldn’t open this image. Try another file."); }} />
                    <span className="muted small">{sizeOf(image.size)} · Public image</span>
                    <button type="button" className="icon-btn" aria-label="Remove image" disabled={busy} onClick={() => attach()}><X aria-hidden /></button>
                </div>
            )}
            {length > 2000 ? <p role="alert" className="error">Shorten your post by {length - 2000} bytes. The limit is 2,000.</p>
                : error && <p className="error" role="alert">{error}</p>}
            <div className="composer-line">
                {images && <input type="file" hidden ref={file} accept={imageTypes.join(",")} data-testid="room-file" onChange={e => {
                    const picked = e.target.files?.[0];
                    if (picked) attach(picked);
                    e.target.value = "";
                }} />}
                <button className="icon-btn" type="button" aria-label="Attach image" title={images ? "JPEG, PNG or WebP up to 256 KiB" : "Images are disabled in this room"} disabled={busy || !images} onClick={() => file.current?.click()}><Camera aria-hidden /></button>
                <MessageField ref={field} rows={1} data-testid="room-text" value={text} readOnly={busy} words={image ? "Add a caption" : "Public message"}
                    onChange={e => setText(e.target.value)} onKeyDown={e => {
                        if (e.key !== "Enter" || e.shiftKey || e.nativeEvent.isComposing || (narrow && !e.ctrlKey && !e.metaKey)) return;
                        e.preventDefault();
                        void send();
                    }} />
                <button type="button" aria-label="Send to room" data-testid="room-send" className="icon-btn send" disabled={!canSend} onClick={() => void send()}><SendHorizontal aria-hidden /></button>
            </div>
        </div>
    );
};

const timeOf = (post: RoomPost) => {
    const value = ms(post.at_ms);
    return value > 0 && value <= 8640000000000000 ? value : 0;
};

const Post = memo(({ post, user, ready, rooms, images, showDay, parent, onReply, onMention, onJump, lookup, onLoad }: {
    post: RoomPost; user: string; ready: boolean; rooms: RoomController; images: boolean; showDay: boolean;
    parent?: RoomPost; onReply: (id: string) => void; onJump: (id: string) => void;
    onMention: (author: string) => void;
    lookup?: OriginalLookup; onLoad: (post: RoomPost) => void;
}) => {
    const at = timeOf(post);
    const fetching = lookup?.state === "loading";
    const requested = lookup?.id === post.reply_to;
    const mine = post.author === user;
    const [panel, setPanel] = useState<string>();
    const [limit, setLimit] = useState(20);
    const [busy, setBusy] = useState(false);
    const [error, setError] = useState("");
    const trigger = useRef<HTMLButtonElement>(null);
    const expanded = useRef<HTMLDivElement>(null);
    const active = post.reactions?.find(r => r.emoji === panel);
    const controls = postId(post.id) + "-reactions";
    // The newest post sits flush against the composer. Reveal the controls
    // without jumping to the latest message when browsing older posts.
    useLayoutEffect(() => {
        expanded.current?.scrollIntoView({block: "nearest"});
    }, [panel, limit]);
    const toggle = (name: string) => {
        setPanel(panel === name ? undefined : name);
        setLimit(20);
        setError("");
    };
    const react = async (emoji: string, on: boolean) => {
        if (!ready || busy) return;
        setBusy(true);
        setError("");
        try {
            await rooms.react(post, emoji, on);
            setPanel(undefined);
            trigger.current?.focus({preventScroll: true});
        } catch (e) {
            setError(why(e));
        } finally {
            setBusy(false);
        }
    };
    return (
        <>
            {showDay && <p className="day"><span>{dayName(at)}</span></p>}
            <article className={mine ? "msg mine" : "msg"} data-testid="room-post" id={postId(post.id)} tabIndex={-1}
                aria-label={post.mentioned ? "Mentioned you" : undefined}
                onKeyDown={e => {
                    if (e.key === "Escape" && panel) {
                        setPanel(undefined);
                        trigger.current?.focus({preventScroll: true});
                    }
                }}>
                <div className="room-post-body">
                    <div className={post.reactions?.length ? "bubble has-reactions" : "bubble"} data-mentioned={post.mentioned || undefined}>
                        {mine ? <span className="from"><Account name={post.author} /></span> :
                            <AuthorOptions rooms={rooms} author={post.author} onMention={onMention} />}
                        {post.reply_to && (parent ? (
                            <button type="button" className="quote" data-testid="room-quote" title="Jump to original post"
                                aria-controls={postId(parent.id)} onClick={() => onJump(parent.id)}>
                                <ReplyPreview post={parent} />
                            </button>
                        ) : (
                            <>
                                {post.reply_to !== post.id && (
                                    <button type="button" className="quote" data-testid="room-load-original" disabled={fetching}
                                        onClick={() => onLoad(post)}><Download aria-hidden /> {fetching && requested ? "Loading…" : "Load original"}</button>
                                )}
                                {((requested && lookup?.state === "failed") || post.reply_to === post.id) && (
                                    <p role="status" className="small" data-testid="room-quote-unavailable">{unavailable}</p>
                                )}
                            </>
                        ))}
                        {post.image && (images ? <RoomImage rooms={rooms} post={post} /> : <p className="small">Images disabled</p>)}
                        {post.text && <p dir="auto" className="text">{post.text}</p>}
                        {!!post.reactions?.length && (
                            <span className="room-counts" role="group" aria-label="Reactions">
                                {post.reactions.map(({emoji, by}) => (
                                    <button key={emoji} type="button" className="reaction" data-testid="room-reaction-count"
                                        data-mine={by.includes(user)} aria-expanded={panel === emoji}
                                        aria-controls={panel === emoji ? controls : undefined}
                                        aria-label={`Who reacted with ${emoji}, ${by.length}`}
                                        onClick={() => toggle(emoji)}><span>{emoji}</span> {by.length}</button>
                                ))}
                            </span>
                        )}
                        {!!at && <time className="meta" title={new Date(at).toLocaleString()}>{clock(at)}</time>}
                    </div>
                    <div className="room-post-tools">
                        <button type="button" className="icon-btn more" data-testid="room-reply" aria-label="Reply" title="Reply"
                            onClick={() => onReply(post.id)}><CornerUpLeft aria-hidden /></button>
                        <button ref={trigger} type="button" className="icon-btn more" data-testid="room-react" aria-label="React" title="React"
                            aria-expanded={panel === "picker"} aria-controls={panel === "picker" ? controls : undefined}
                            onClick={() => toggle("picker")}><SmilePlus aria-hidden /></button>
                    </div>
                </div>
                {active && (
                    <div ref={expanded} className="who room-reactors" id={controls} data-testid="room-reactors">
                        <ul aria-label={`Reacted with ${active.emoji}`}>
                            {active.by.slice(0, limit).map(name => <li key={name}><Account name={name} /></li>)}
                        </ul>
                        {active.by.length > limit && <button type="button" className="btn"
                            onClick={() => setLimit(limit + 20)}>Show more</button>}
                    </div>
                )}
                {panel === "picker" && (
                    <div ref={expanded} className="room-reaction-picker" id={controls} data-testid="room-reaction-picker">
                        <div className="pick" role="group" aria-label="Choose a reaction">
                            {REACTIONS.map(emoji => {
                                const on = !!post.reactions?.some(r => r.emoji === emoji && r.by.includes(user));
                                return <button key={emoji} type="button" className="emoji" aria-pressed={on}
                                    aria-label={`${on ? "Remove" : "Add"} ${emoji} reaction`} disabled={busy || !ready}
                                    onClick={() => void react(emoji, !on)}>{emoji}</button>;
                            })}
                        </div>
                        {!ready && !busy && <p className="small muted">A ready reservation is required to react.</p>}
                    </div>
                )}
                {error && <p className="error small" role="alert">{error}</p>}
            </article>
        </>
    );
});
Post.displayName = "Post";

export const RoomStream = ({ rooms, room }: { rooms: RoomController; room: Room }) => {
    const { name } = room;
    const { user } = useChat();
    const [view, setView] = useState<RoomView>({ posts: [], peers: 0, bytes: 0, more: false, error: "", loading: true, images: room.images, slow: room.slow, muted: [] });
    const [busy, setBusy] = useState(false);
    const [error, setError] = useState("");
    const [reading, setReading] = useState(false);
    const [help, setHelp] = useState(false);
    const [replyId, setReply] = useState<string>();
    const mention = useRef<(author: string) => void>(null);
    const insertMention = useCallback((author: string) => mention.current?.(author), []);
    const [original, setOriginal] = useState<OriginalLookup>();
    const fetchingOriginal = useRef(false);
    const { posts, byId } = useMemo(() => {
        const muted = new Set(view.muted);
        const posts = view.posts.filter(p => p.room === name && !muted.has(p.author));
        return { posts, byId: new Map(posts.map(p => [p.id, p])) };
    }, [name, view.posts, view.muted]);
    const log = useRef<HTMLDivElement>(null);
    const anchor = useRef<{ element: HTMLElement; offset: number } | null>(null);
    const position = useRef({ latest: true, top: 0, first: "", height: 0 });
    const pending = useRef(false);
    useEffect(() => rooms.open(name, setView), [rooms, name]);

    const latest = () => {
        const box = log.current;
        if (box) {
            position.current.latest = true;
            box.scrollTop = box.scrollHeight;
            position.current.top = box.scrollTop;
        }
        anchor.current = null;
        setReading(false);
    };
    const read = async (action: "older" | "latest" | "peers") => {
        if (pending.current || (action === "older" && (view.loading || !view.more))) return;
        pending.current = true;
        setBusy(true);
        setError("");
        try {
            if (action === "older") {
                const box = log.current;
                if (box) {
                    const top = box.getBoundingClientRect().top;
                    for (const element of box.querySelectorAll<HTMLElement>("article")) {
                        const rect = element.getBoundingClientRect();
                        if (rect.bottom > top) {
                            anchor.current = { element, offset: rect.top - top };
                            position.current.latest = false;
                            break;
                        }
                    }
                }
                await rooms.older();
            } else if (action === "latest") {
                if (view.detached) await rooms.latest();
                latest();
            } else await rooms.refresh();
        } catch (e) {
            setError(why(e));
        } finally {
            setBusy(false);
            pending.current = false;
        }
    };
    const loadOriginal = useCallback(async (post: RoomPost) => {
        const id = post.reply_to;
        if (!id || id === post.id || fetchingOriginal.current) return;
        fetchingOriginal.current = true;
        setOriginal({ id, state: "loading" });
        let found = false;
        try {
            found = await rooms.fetchReply(post);
        } catch {
            found = false;
        } finally {
            fetchingOriginal.current = false;
            setOriginal(current => current?.id === id ? { id, state: found ? "ready" : "failed" } : current);
        }
    }, [rooms]);
    const jump = useCallback((id: string) => {
        const box = log.current;
        const target = document.getElementById(postId(id));
        if (!box || !target || !box.contains(target)) return;
        setOriginal(undefined);
        target.focus({ preventScroll: true });
        target.scrollIntoView({ block: "center", behavior: "instant" });
        position.current.top = box.scrollTop;
        position.current.latest = box.scrollHeight - box.scrollTop - box.clientHeight < 36;
        setReading(!position.current.latest);
    }, []);
    const first = posts[0]?.id ?? "";
    useLayoutEffect(() => {
        const box = log.current;
        if (!box) return;
        const old = position.current;
        if (old.latest) box.scrollTop = box.scrollHeight;
        else if (first !== old.first) {
            const pinned = anchor.current;
            if (pinned && box.contains(pinned.element)) {
                box.scrollTop += pinned.element.getBoundingClientRect().top - box.getBoundingClientRect().top - pinned.offset;
            } else {
                box.scrollTop = old.top + box.scrollHeight - old.height;
            }
            anchor.current = null;
        }
        position.current = { latest: old.latest, top: box.scrollTop, first, height: box.scrollHeight };
    }, [posts, first, replyId]);
    useLayoutEffect(() => {
        if (original?.state === "ready" && byId.has(original.id)) jump(original.id);
    }, [original, byId, jump]);

    return (
        <>
            <RoomDetails rooms={rooms} room={room} view={view} />
            <div className="room-presence">
                <span className="room-status" data-online={view.peers > 0}>
                    {view.peers ? view.peers.toLocaleString() + (view.peers === 1 ? " peer connected" : " peers connected") : "No peers connected"}
                </span>
                {view.slow > 0 && <span className="small">Slow mode · {view.slow}s</span>}
                {!view.peers && (
                    <div className="room-tools">
                        <button className="btn" type="button" data-testid="room-help" aria-expanded={help} aria-controls="room-help" onClick={() => setHelp(!help)}>Help</button>
                        <button className="btn" type="button" data-testid="find-room-peers" disabled={busy} onClick={() => void read("peers")}><RefreshCw aria-hidden /> Find peers</button>
                    </div>
                )}
            </div>
            {!view.peers && <div id="room-help" className="room-help" hidden={!help}>
                <p>Live posts, earlier history and images need another room member online. Your device can only show what it already has until you connect.</p>
                <p>Check who can reach you in Home. Make sure your browser and network allow WebRTC, then choose Find peers.</p>
            </div>}
            {(error || view.error) && <p role="alert" className="error pad">{error || view.error}</p>}
            <div className="log room-log" data-testid="room-log" ref={log} tabIndex={0} aria-label="Room history" role="region"
                onScroll={e => {
                    const box = e.currentTarget;
                    const up = box.scrollTop < position.current.top;
                    if (anchor.current && position.current.top !== box.scrollTop) {
                        anchor.current.offset = anchor.current.element.getBoundingClientRect().top - box.getBoundingClientRect().top;
                    }
                    const nearEnd = box.scrollHeight - box.scrollTop - box.clientHeight < 36;
                    position.current = { top: box.scrollTop, first, height: box.scrollHeight, latest: nearEnd };
                    setReading(!nearEnd);
                    if (up && box.scrollTop < 64) void read("older");
                }}
                onWheel={e => { if (e.deltaY < 0 && e.currentTarget.scrollTop <= 0) void read("older"); }}
                onKeyDown={e => { if (["ArrowUp", "Home", "PageUp"].includes(e.key) && e.currentTarget.scrollTop <= 0) void read("older"); }}>
                {view.more && <button type="button" className="btn room-older" data-testid="room-older" disabled={view.loading || busy} onClick={() => void read("older")}>Load older messages</button>}
                {!posts.length && <div className="room-empty">
                    <span role="status">{view.loading ? "Loading messages…" : "No messages here yet."}</span>
                    <p>History is available from connected peers.</p>
                    {!view.peers && <p>Choose Help to check your connection.</p>}
                </div>}
                <div role="log" aria-label="Public messages" aria-live="polite" className="thread">
                    {posts.map((post, i) => {
                        const at = timeOf(post);
                        const day = at && (!i || dayKey(at) !== dayKey(timeOf(posts[i - 1])));
                        const parent = post.reply_to && post.reply_to !== post.id ? byId.get(post.reply_to) : undefined;
                        const lookup = post.reply_to && !parent ? original : undefined;
                        return <Post key={post.id} post={post} user={user} ready={canSubmit(view.work)} images={view.images} rooms={rooms} showDay={!!day}
                            parent={parent} onReply={setReply} onMention={insertMention} onJump={jump} onLoad={loadOriginal} lookup={lookup} />;
                    })}
                </div>
            </div>
            {(reading || view.detached) && <button type="button" className="btn room-latest" data-testid="room-latest" disabled={busy || view.loading} onClick={() => void read("latest")}><ArrowDown aria-hidden /> Jump to latest</button>}
            {!!view.work?.target && <div className="room-work">
                <span aria-live="polite"><strong>PoWeR Play · {view.work.target}/s</strong>{" "}
                {view.work.state === "ready" ? "Ready. A new reservation starts after each post or reaction." :
                view.work.state === "preparing" ? "Preparing your next reservation…" :
                view.work.state === "sending" ? "Sending…" :
                (view.work.state === "expired" ? "Reservation expired. " : "") + "Use this device’s CPU to prepare one post or reaction. Valid for 10 minutes."}
                </span>
                {view.work.state==="off" || view.work.state==="expired" ?
                <button type="button" className="btn" data-testid="room-prepare" onClick={()=>rooms.prepare(true)}>Prepare</button> :
                <button type="button" className="btn" data-testid="room-stop" disabled={view.work.state==="sending"} onClick={()=>rooms.prepare(false)}>Stop</button>}
            </div>}
            <RoomComposer rooms={rooms} mention={mention} work={view.work} images={view.images} replyId={replyId} reply={replyId ? byId.get(replyId) : undefined}
                clearReply={() => setReply(current => current === replyId ? undefined : current)} />
        </>
    );
};
