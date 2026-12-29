// ONE LINE OF A THREAD: a message in its bubble (who, what it answers, the
// text, what is attached, when, how far it got, the reactions), or a line
// of the conversation's own (a missed call, a change of a group's members,
// changed safety info).
//
// The text is drawn as the characters it is: nothing in it is a link, a
// picture or an account's name, whatever it looks like.
import { CornerUpLeft, Download, Phone, Video, PhoneMissed, RotateCw, ShieldAlert, SmilePlus, Trash2 } from "../../vendor/icons.mjs";
import { Fragment, memo, useEffect, useRef, useState } from "react";

import { PersonActions } from "./people-actions";
import { Account } from "./account";
import { Face } from "./face";
import { blobUrl, useBlobUrl } from "../hooks/use-blob";
import { useChat } from "../hooks/use-chat";
import { isPicture } from "../lib/attachments";
import { clock, sizeOf } from "../lib/format";
import { type AttachmentLine, type ChatPlugin, type Hex, type MessageLine, type MessageState, fromHex, ms, why } from "../plugin";

/** The reactions offered: a small fixed set of plain Unicode characters. */
export const REACTIONS = ["\u{1F44D}", "❤️", "\u{1F602}", "\u{1F62E}", "\u{1F622}", "\u{1F64F}"];

const STATE_WORDS: Record<MessageState, string> = {
    sending: "Sending",
    waiting: "Waiting",
    sent: "Sent",
    delivered: "Delivered",
    read: "Read",
    failed: "Not sent",
};

const bytesOf = (plugin: ChatPlugin, conv: Hex, id: Hex, index: number) => async () => fromHex(await plugin.call("attachment", { conv, id, index }));

const Picture = ({ conv, id, at }: { conv: Hex; id: Hex; at: AttachmentLine }) => {
    const { plugin } = useChat();
    const url = useBlobUrl(bytesOf(plugin, conv, id, at.index), at.mime, `${conv}.${id}.${at.index}`);
    if (url === null) return <span className="file muted">{at.name}: could not be opened</span>;
    return url ? <img className="picture" src={url} alt={at.name} data-testid="attachment-picture" /> : <span className="picture loading" role="img" aria-label={at.name} />;
};

const FileChip = ({ conv, id, at }: { conv: Hex; id: Hex; at: AttachmentLine }) => {
    const { plugin } = useChat();
    const [error, setError] = useState("");
    const save = async () => {
        setError("");
        try {
            const url = blobUrl(await bytesOf(plugin, conv, id, at.index)(), at.mime || "application/octet-stream");
            const link = document.createElement("a");
            link.href = url;
            link.download = at.name;
            link.click();
            setTimeout(() => URL.revokeObjectURL(url), 30_000);
        } catch (e) {
            setError(why(e));
        }
    };
    return (
        <span className="file" data-testid="attachment-file">
            <span className="file-name">{at.name}</span>
            <small className="muted">{sizeOf(at.size)}</small>
            <button type="button" className="icon-btn" aria-label={`Save ${at.name}`} onClick={() => void save()}>
                <Download aria-hidden />
            </button>
            {error && <small role="alert" className="error">{error}</small>}
        </span>
    );
};

/** The accounts a group line is about: the plugin's text, split at spaces and commas. */
const namesIn = (text: string) => text.split(/[\s,]+/).filter(Boolean);

const Accounts = ({ names }: { names: string[] }) => (
    <>
        {names.map((name, i) => (
            <Fragment key={name}>
                {i > 0 && (i === names.length - 1 ? " and " : ", ")}
                <Account name={name} />
            </Fragment>
        ))}
    </>
);

/** A line of the conversation's own. (What `note` and `text` mean for each kind: ../plugin.ts `MessageLine.note`.) */
const SystemLine = ({ line }: { line: MessageLine }) => {
    const who = line.mine ? "You" : <Account name={line.from} />;
    let said: React.ReactNode;
    if (line.kind === "call") {
        const [mode, duration] = line.text.split(" ");
        const seconds = /^\d{1,10}$/.test(duration) ? Number(duration) : 0;
        const time = `${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, "0")}`;
        const result: Record<string, string> = {
            answered: time, missed: "Missed", "no-answer": "No answer", cancelled: "Cancelled", busy: "Busy", declined: "Declined",
        };
        const Icon = line.note === "missed" ? PhoneMissed : mode === "video" ? Video : Phone;
        said = <><Icon aria-hidden /> {mode === "video" ? "Video call" : "Voice call"}{!line.mine && <> from {who}</>} · {result[line.note] || "Ended"}</>;
    } else if (line.kind === "missed")
        said = (
            <>
                <PhoneMissed aria-hidden /> {line.mine ? `No answer to your ${line.note === "video" ? "video call" : "call"}` : <>Missed {line.note === "video" ? "video call" : "call"} from {who}</>}
            </>
        );
    else if (line.kind === "safety")
        said = (
            <>
                <ShieldAlert aria-hidden /> The safety info of <Account name={line.from} /> changed
            </>
        );
    else if (line.note === "created") said = <>{who} created the group “<span data-civility="group" data-civ-author={line.from}>{line.text}</span>”</>;
    else if (line.note === "renamed") said = <>{who} named the group “<span data-civility="group" data-civ-author={line.from}>{line.text}</span>”</>;
    else if (line.note === "added") said = <>{who} added <Accounts names={namesIn(line.text)} /></>;
    else if (line.note === "removed") said = <>{who} removed <Accounts names={namesIn(line.text)} /></>;
    else if (line.note === "left") said = <>{who} left the group</>;
    else if (line.note === "picture") said = line.text ? <>{who} changed the group’s picture</> : <>{who} removed the group’s picture</>;
    else said = line.text;
    return (
        <li className="system" data-testid="system-line" data-mid={line.id} data-kind={line.kind}>
            <span>
                {said} <time className="muted">{clock(ms(line.sent_ms))}</time>
            </span>
        </li>
    );
};

export type MessageProps = {
    conv: Hex;
    line: MessageLine;
    /** A group: who wrote each message of somebody else's is said. */
    group: boolean;
    showTime: boolean;
    first: boolean;
    last: boolean;
    avatar?: string;
    /** A request offers person and report actions only. No attachment is fetched or drawn. */
    request: boolean;
    onReply: (line: MessageLine) => void;
    onJump: (id: Hex) => void;
    onError: (text: string) => void;
};

export const Message = memo(({ conv, line, group, showTime, first, last, avatar, request, onReply, onJump, onError }: MessageProps) => {
    const { plugin, user } = useChat();
    const [open, setOpen] = useState(false);
    const [who, setWho] = useState(false);
    const [sure, setSure] = useState(false);
    const row = useRef<HTMLLIElement>(null);
    const trigger = useRef<HTMLButtonElement | null>(null);
    const toggle = (event: React.MouseEvent<HTMLButtonElement>) => {
        trigger.current = event.currentTarget;
        setOpen(!open);
        setSure(false);
    };
    useEffect(() => {
        if (!open) return;
        const dismiss = (e: Event) => {
            if (!row.current?.contains(e.target as Node)) setOpen(false);
        };
        const escape = (e: KeyboardEvent) => {
            if (e.key === "Escape") {
                setOpen(false);
                trigger.current?.focus();
            }
        };
        document.addEventListener("pointerdown", dismiss);
        document.addEventListener("focusin", dismiss);
        document.addEventListener("keydown", escape);
        return () => {
            document.removeEventListener("pointerdown", dismiss);
            document.removeEventListener("focusin", dismiss);
            document.removeEventListener("keydown", escape);
        };
    }, [open]);
    if (line.kind !== "text") return <SystemLine line={line} />;
    const report = () => {
        setOpen(false);
        // Never disclose private text, attachment bytes, or private links.
        if (!window.Civility) return onError("Civility is unavailable.");
        void window.Civility.report({ author: line.from, scope: "message", item: line.id })
            .catch(e => onError(why(e)));
    };
    const act = (run: Promise<unknown>) => void run.catch((e) => onError(why(e)));
    const react = (emoji: string, on: boolean) => {
        setOpen(false);
        act(plugin.call("react", { conv, target: line.id, emoji, on }));
    };
    return (
        <li ref={row} className={line.mine ? "msg mine" : "msg"} data-first={first} data-last={last} data-testid="message" data-mid={line.id} data-state={line.mine ? line.state : undefined}>
            {!line.mine && last && <button type="button" className="msg-avatar" data-testid="message-avatar"
                aria-label={"Message actions for " + line.from} aria-expanded={open} onClick={toggle}>
                <Face account={line.from} avatar={avatar} size={32} />
            </button>}
            <div className="bubble" onClick={event => {
                if ((event.target as Element).closest("button, a, .civility-caption") || window.getSelection()?.isCollapsed === false) return;
                event.currentTarget.querySelector<HTMLButtonElement>(".meta")?.click();
            }}>
                {group && first && !line.mine && (
                    <span className="from">
                        <Account name={line.from} />
                    </span>
                )}
                {line.reply_to && (
                    <button type="button" className="quote" data-testid="reply-quote" onClick={() => onJump(line.reply_to!)}>
                        <CornerUpLeft aria-hidden /> <span data-civility="preview">{line.reply_preview ?? "A message"}</span>
                    </button>
                )}
                {line.text && <p className="text" data-civility="message" data-civ-menu={line.mine ? "none" : "true"} data-civ-author={line.from} data-civ-item={line.mine ? "" : line.id}>{line.text}</p>}
                {!request && line.attachments.length > 0 && (
                    <div className="attached">
                        {line.attachments.map((at) => (isPicture(at.mime) ? <Picture key={at.index} conv={conv} id={line.id} at={at} /> : <FileChip key={at.index} conv={conv} id={line.id} at={at} />))}
                    </div>
                )}
                <button type="button" className="meta" data-testid={request ? "request-time" : "message-more"}
                    aria-label={"Message actions at " + clock(ms(line.sent_ms))} aria-expanded={open} onClick={toggle}>
                    {(open || showTime) && <time>{clock(ms(line.sent_ms))}</time>}
                    {line.mine && (
                        <span className="state" data-testid="state" title={line.note || undefined}>
                            {STATE_WORDS[line.state] ?? line.state}
                            {(line.state === "failed" || line.state === "waiting") && line.note ? `: ${line.note}` : ""}
                        </span>
                    )}
                </button>
                {line.mine && line.state === "failed" && (
                    <button type="button" className="btn retry" data-testid="retry" onClick={() => act(plugin.call("retry", { conv, id: line.id }))}>
                        <RotateCw aria-hidden /> Try again
                    </button>
                )}
            </div>
            {line.reactions.length > 0 && (
                <div className="reactions" data-testid="reactions">
                    {line.reactions.map((r) => {
                        const mine = r.by.includes(user);
                        return (
                            <button key={r.emoji} type="button" className="reaction" data-testid="reaction" aria-pressed={mine} aria-label={`${r.emoji} ${r.by.length}${mine ? ", yours: remove" : ": add yours"}`} disabled={request} onClick={() => react(r.emoji, !mine)}>
                                <span>{r.emoji}</span> {r.by.length}
                            </button>
                        );
                    })}
                    <button type="button" className="reaction quiet" aria-expanded={who} data-testid="reactions-who" onClick={() => setWho(!who)}>
                        Who
                    </button>
                </div>
            )}
            {who && line.reactions.length > 0 && (
                <ul className="who" data-testid="reactions-by">
                    {line.reactions.map((r) => (
                        <li key={r.emoji}>
                            <span>{r.emoji}</span> <Accounts names={r.by} />
                        </li>
                    ))}
                </ul>
            )}
            {open && (
                <div className="actions" data-testid="message-actions" role="group" aria-label="Message actions">

                    {!request && <>
                    <span className="pick">
                        <SmilePlus aria-hidden />
                        {REACTIONS.map((emoji) => {
                            const mine = line.reactions.some((r) => r.emoji === emoji && r.by.includes(user));
                            return (
                                <button key={emoji} type="button" className="emoji" aria-pressed={mine} aria-label={`React ${emoji}`} onClick={() => react(emoji, !mine)}>
                                    {emoji}
                                </button>
                            );
                        })}
                    </span>
                    <button type="button" className="btn" onClick={() => (setOpen(false), onReply(line))}>
                        <CornerUpLeft aria-hidden /> Reply
                    </button>
                    {sure ? (
                        <button type="button" className="btn danger" onClick={() => (setOpen(false), act(plugin.call("delete_for_me", { conv, id: line.id })))}>
                            <Trash2 aria-hidden /> Delete it on my devices
                        </button>
                    ) : (
                        <button type="button" className="btn" onClick={() => setSure(true)}>
                            <Trash2 aria-hidden /> Delete for me
                        </button>
                    )}
                    </>}
                    {!line.mine && trigger.current?.classList.contains("msg-avatar") &&
                        <PersonActions account={line.from} close={() => setOpen(false)} />}
                    {!line.mine && <button type="button" className="btn" data-testid="message-report" onClick={report}>Report</button>}
                </div>
            )}
        </li>
    );
});
Message.displayName = "Message";
