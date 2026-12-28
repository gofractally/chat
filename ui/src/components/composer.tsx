import { veil } from "../veil";
// WHERE A MESSAGE IS WRITTEN. The draft is the plugin's (`set_draft`, a
// moment after the last key; every device of the account has it), the
// reply is a bar above the text, and what is attached is checked against
// the caps before anything is read (lib/attachments.ts). On a wide frame
// Enter sends and Shift+Enter makes a line; on a phone Enter makes a line
// and the button sends.
import { CornerUpLeft, Paperclip, SendHorizontal, X } from "../../vendor/icons.mjs";
import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";

import { MessageField } from "./fields";
import { useChat, useEvent } from "../hooks/use-chat";
import { CAP_WORDS, OFFLINE_CAP, type Picked, TEXT_CAP, refusal } from "../lib/attachments";
import { sizeOf } from "../lib/format";
import { growToFit } from "../lib/grow";
import { type Hex, type MessageLine, toHex, why } from "../plugin";

/** How long after the last key the draft is given to the plugin. */
export const DRAFT_MS = 400;
/** How long after the last key the other side is told that nobody types any more. */
const TYPING_MS = 4000;

export const Composer = ({
    conv,
    draft,
    reply,
    onCancelReply,
    onSent,
}: {
    conv: Hex;
    /** The draft the plugin had when the conversation was opened. */
    draft: string;
    reply: MessageLine | null;
    onCancelReply: () => void;
    onSent: () => void;
}) => {
    const { plugin, narrow } = useChat();
    const [text, setText] = useState(draft);
    const [picked, setPicked] = useState<Picked[]>([]);
    const [checking, setChecking] = useState(false);
    const [sending, setSending] = useState(false);
    const pending = useRef(false);
    const [error, setError] = useState("");
    const input = useRef<HTMLTextAreaElement>(null);
    // (The field grows with its text where the browser does not do that by itself: lib/grow.ts.)
    useLayoutEffect(() => {
        if (input.current) growToFit(input.current, getComputedStyle(input.current));
    }, [text]);
    const files = useRef<HTMLInputElement>(null);

    // THE DRAFT: given to the plugin once after a burst of keys, and at once when the conversation is left.
    const unsaved = useRef<{ text: string; timer: ReturnType<typeof setTimeout> } | null>(null);
    /** The draft as the plugin has it, as far as this composer knows: what it last gave, or was last given. */
    const had = useRef(draft);
    /** Counts every key and every draft given: an answer to a question asked before one of them is out of date. */
    const edits = useRef(0);
    const saveDraft = useCallback(
        (now: string) => {
            if (unsaved.current) clearTimeout(unsaved.current.timer);
            unsaved.current = null;
            edits.current++;
            had.current = now;
            void plugin.call("set_draft", { conv, text: now }).catch(() => undefined);
        },
        [plugin, conv],
    );
    // WHO TYPES: told when the first key of a burst falls, and untold when the keys stop.
    const typing = useRef<ReturnType<typeof setTimeout> | null>(null);
    const stopTyping = useCallback(() => {
        if (!typing.current) return;
        clearTimeout(typing.current);
        typing.current = null;
        void plugin.call("typing", { conv, on: false }).catch(() => undefined);
    }, [plugin, conv]);
    useEffect(
        () => () => {
            if (unsaved.current) saveDraft(unsaved.current.text);
            stopTyping();
        },
        [saveDraft, stopTyping],
    );

    // THE DRAFT ANOTHER DEVICE OF THE ACCOUNT WROTE: when the plugin says the conversation changed, its draft is
    // read, and taken where it is another one than this composer last gave or was given, UNLESS something was
    // typed here meanwhile (a key since the question was asked, or text the plugin has not got): what is being
    // written is never replaced.
    useEvent(plugin, "changed", (said) => {
        if (said.conv !== conv || unsaved.current || pending.current) return;
        const asked = edits.current;
        void plugin
            .call("conversation", { conv })
            .then((info) => {
                if (edits.current !== asked || unsaved.current || pending.current || info.draft === had.current) return;
                const mine = had.current;
                had.current = info.draft;
                setText((now) => (now === mine ? info.draft : now));
            })
            .catch(() => undefined);
    });

    const typed = (now: string) => {
        edits.current++;
        setText(now);
        if (unsaved.current) clearTimeout(unsaved.current.timer);
        unsaved.current = { text: now, timer: setTimeout(() => saveDraft(now), DRAFT_MS) };
        if (!now) return stopTyping();
        if (typing.current) clearTimeout(typing.current);
        else void plugin.call("typing", { conv, on: true }).catch(() => undefined);
        typing.current = setTimeout(stopTyping, TYPING_MS);
    };

    const choose = async (list: FileList | null) => {
        setError("");
        setChecking(true);
        let now = picked;
        for (const file of Array.from(list ?? [])) {
            const no = refusal(file, now);
            if (no) {
                setError(no);
                continue;
            }
            try {
                await veil().requireFile(file, file.name);
                now = [...now, { name: file.name, mime: file.type || "application/octet-stream", bytes: new Uint8Array(await file.arrayBuffer()) }];
            } catch (error) {
                setError(why(error));
            }
        }
        setPicked(now);
        setChecking(false);
        if (files.current) files.current.value = "";
    };

    // The plugin may need the author to review the message. Keep the draft,
    // its whitespace, attachments and reply target until sending succeeds.
    const send = async () => {
        const body = text.trim();
        if (pending.current || checking || (!body && !picked.length)) return;
        pending.current = true;
        setSending(true);
        setError("");
        if (unsaved.current) saveDraft(text);
        stopTyping();
        try {
            await plugin.call("send_text", {
                conv,
                text: body,
                reply_to: reply?.id ?? null,
                attachments: picked.map((p) => ({ name: p.name, mime: p.mime, bytes: toHex(p.bytes) })),
            });
            if (!input.current) return;
            setText("");
            setPicked([]);
            // send_text clears the saved draft as part of storing the message.
            had.current = "";
            edits.current++;
            onSent();
        } catch (e) {
            setError(why(e));
        } finally {
            pending.current = false;
            setSending(false);
            input.current?.focus();
        }
    };

    const attached = picked.reduce((n, p) => n + p.bytes.length, 0);
    return (
        <div className="composer" data-testid="composer">
            {reply && (
                <div className="reply-bar" data-testid="reply-bar">
                    <CornerUpLeft aria-hidden />
                    <span className="reply-text">{reply.text || reply.attachments[0]?.name || "A message"}</span>
                    <button type="button" className="icon-btn" aria-label="Do not reply" disabled={sending} onClick={onCancelReply}>
                        <X aria-hidden />
                    </button>
                </div>
            )}
            {picked.length > 0 && (
                <ul className="picked" data-testid="picked">
                    {picked.map((p, i) => (
                        <li key={`${i}.${p.name}`}>
                            <span className="file-name">{p.name}</span> <small className="muted">{sizeOf(p.bytes.length)}</small>
                            <button type="button" className="icon-btn" disabled={checking || sending} aria-label={`Remove ${p.name}`} onClick={() => setPicked(picked.filter((_, at) => at !== i))}>
                                <X aria-hidden />
                            </button>
                        </li>
                    ))}
                    {attached > OFFLINE_CAP && <li className="muted small">Too large to be left for somebody offline: it is delivered when they are online.</li>}
                </ul>
            )}
            {error && (
                <p role="alert" className="error" data-testid="composer-error">
                    {error}
                </p>
            )}
            <div className="composer-line">
                <input ref={files} type="file" multiple hidden disabled={checking || sending} data-testid="file-input" onChange={(e) => void choose(e.target.files)} />
                <button type="button" className="icon-btn" disabled={checking || sending} aria-label="Attach a picture or a file" title={CAP_WORDS} onClick={() => files.current?.click()}>
                    <Paperclip aria-hidden />
                </button>
                <MessageField
                    ref={input}
                    data-testid="composer-text"
                    words="Message"
                    rows={1}
                    maxLength={TEXT_CAP}
                    readOnly={sending}
                    value={text}
                    onChange={(e) => typed(e.target.value)}
                    onKeyDown={(e) => {
                        if (e.key !== "Enter" || e.shiftKey || narrow || e.nativeEvent.isComposing) return;
                        e.preventDefault();
                        send();
                    }}
                />
                <button type="button" className="icon-btn send" aria-label="Send" data-testid="send" disabled={sending || checking || (!text.trim() && picked.length === 0)} onClick={send}>
                    <SendHorizontal aria-hidden />
                </button>
            </div>
            <p className="caps muted small" data-testid="caps">
                {checking ? "Checking attachments on this device…" : CAP_WORDS}
            </p>
        </div>
    );
};
