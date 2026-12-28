// A CALL, as the plugin tells it (`call` events) and as the carriers'
// module has its media (../rtc/types.ts). The state, who is in it and
// whether it is VERIFIED are the plugin's and nothing else's: "verified" is
// said only from the event's `verified`. "direct" / "relayed" is said only
// from what the rtc module read of the connection, and nothing is said
// where it has not. The buttons press the module's callbacks; the module
// gives the page the verified streams alone. No media acquisition on render.
import { Mic, MicOff, Phone, PhoneOff, ShieldCheck, Video, VideoOff, X } from "../../vendor/icons.mjs";
import { useEffect, useRef, useState, useSyncExternalStore } from "react";

import { Account } from "./account";
import { useChat } from "../hooks/use-chat";
import { type CallLine } from "../plugin";
import { ring } from "../lib/ring";
import { callError } from "../lib/call-error";

function Stream({ stream, self, picture, sink, account }: {
    stream: MediaStream; self?: boolean; picture: boolean; sink?: string; account: string;
}) {
    const ref = useRef<HTMLVideoElement>(null);
    const [blocked, setBlocked] = useState(false);
    const [outputError, setOutputError] = useState(false);
    const play = () => {
        const el = ref.current;
        if (el?.srcObject !== stream) return;
        void el.play().then(() => setBlocked(false), () => setBlocked(true));
    };
    useEffect(() => {
        const el = ref.current;
        if (!el) return;
        el.srcObject = stream;
        el.muted = !!self;
        play();
        return () => { el.pause(); el.srcObject = null; };
    }, [stream, self]);
    useEffect(() => {
        const el = ref.current;
        if (!self && el && typeof el.setSinkId === "function" && sink) {
            void el.setSinkId(sink).then(() => setOutputError(false), () => setOutputError(true));
        }
    }, [sink, self]);
    return <div className={picture ? "video-tile" : "audio-tile"}>
        <video ref={ref} autoPlay playsInline muted={!!self} hidden={!picture}
            data-testid={self ? "local-media" : "remote-media"} aria-label={self ? "Your camera" : `@${account}`} />
        {picture && <small>{self ? "You" : <Account name={account} />}</small>}
        {blocked && <button type="button" className="btn" onClick={play}>Play {self ? "preview" : "call"}</button>}
        {outputError && <span role="alert">Couldn’t select this audio output.</span>}
    </div>;
}

const reasons: Record<string, string> = {
    "no-answer": "No answer", declined: "Declined", busy: "Busy", cancelled: "Cancelled",
    "answered-elsewhere": "Answered on another device", "declined-elsewhere": "Declined on another device",
    unverified: "Couldn’t verify this connection", failed: "Connection failed",
    missed: "Missed call", unreachable: "Couldn’t reach this account", over: "",
};

const SAID: Record<CallLine["state"], (video: boolean) => string> = {
    "ringing-out": (video) => (video ? "Video calling…" : "Calling…"),
    "ringing-in": (video) => (video ? "Incoming video call" : "Incoming call"),
    connecting: () => "Connecting…",
    active: (video) => (video ? "Video call" : "Call"),
    ended: () => "Call ended",
};

const Call = ({ call }: { call: CallLine }) => {
    const { rtc, user, dismissCall } = useChat();
    // (A change of any call's media draws this one again: a number that moves is all the store is asked for.)
    const stamp = useRef(0);
    useSyncExternalStore(
        (changed) =>
            rtc.subscribe(() => {
                stamp.current++;
                changed();
            }),
        () => stamp.current,
    );
    const media = rtc.media(call.call);
    const [error, setError] = useState("");
    const [busy, setBusy] = useState(false);
    useEffect(() => {
        if (call.state === "ringing-in" || call.state === "ringing-out") return ring(call.state === "ringing-in");
    }, [call.state]);
    const press = (run: () => Promise<unknown>) => () => {
        setError("");
        setBusy(true);
        run().catch((e) => setError(callError(e))).finally(() => setBusy(false));
    };
    const others = [call.from, ...call.peers.map((p) => p.account)].filter((a, i, all) => a !== user && all.indexOf(a) === i);
    const live = call.state === "ringing-out" || call.state === "connecting" || call.state === "active";
    return (
        <section className="call" data-testid="call" data-call={call.call} data-state={call.state} aria-label="Call">
            <div className="call-line">
                <span className="call-who">
                    <b>{SAID[call.state](call.video)}</b>
                    {others.map((account) => (
                        <Account key={account} name={account} />
                    ))}
                    {call.state === "ended" && call.reason && <span className="muted">{reasons[call.reason] ?? call.reason}</span>}
                </span>
                {call.verified && call.state !== "ended" && (
                    <span className="badge ok" data-testid="call-verified">
                        <ShieldCheck aria-hidden /> verified
                    </span>
                )}
                {media.route && call.state === "active" && (
                    <span className="badge" data-testid="call-route">
                        {media.route}
                    </span>
                )}
                <span className="grow" />
                {call.state === "ringing-in" && (
                    <>
                        <button type="button" className="btn ok" disabled={busy} onClick={press(() => rtc.accept(call.call, call.video))}>
                            {call.video ? <Video aria-hidden /> : <Phone aria-hidden />} Accept
                        </button>
                        {call.video && <button type="button" className="btn" disabled={busy} onClick={press(() => rtc.accept(call.call, false))}>
                            <Phone aria-hidden /> Audio only
                        </button>}
                        <button type="button" className="btn danger" onClick={press(() => rtc.decline(call.call))}>
                            <PhoneOff aria-hidden /> Decline
                        </button>
                    </>
                )}
                {live && (
                    <>
                        <button type="button" className="btn" aria-pressed={media.muted} onClick={() => rtc.setMuted(call.call, !media.muted)}>
                            {media.muted ? <MicOff aria-hidden /> : <Mic aria-hidden />} {media.muted ? "Unmute" : "Mute"}
                        </button>
                        {call.video && (
                            <button type="button" className="btn" aria-pressed={media.camera} disabled={busy} onClick={press(() => rtc.setCamera(call.call, !media.camera))}>
                                {media.camera ? <Video aria-hidden /> : <VideoOff aria-hidden />} {media.camera ? "Camera off" : "Camera on"}
                            </button>
                        )}
                        {media.camera && media.cameras > 1 && <button type="button" className="btn" disabled={busy}
                            onClick={press(() => rtc.switchCamera(call.call))}>Switch camera</button>}
                        {media.outputs.length > 1 && <button type="button" className="btn" onClick={() => {
                            const index = media.outputs.findIndex(o => o.id === media.output);
                            rtc.setOutput(call.call, media.outputs[(index + 1) % media.outputs.length].id);
                        }}>{media.outputs.find(o => o.id === media.output)?.label || "Audio output"}</button>}
                        <button type="button" className="btn danger solid" onClick={press(() => rtc.hangup(call.call))}>
                            <PhoneOff aria-hidden /> Hang up
                        </button>
                    </>
                )}
                {call.state === "ended" && (
                    <button type="button" className="icon-btn" aria-label="Dismiss" onClick={() => dismissCall(call.call)}>
                        <X aria-hidden />
                    </button>
                )}
            </div>
            {error && (
                <p role="alert" className="error">
                    {error}
                </p>
            )}
            {live && <div className="call-stage" data-call-media={call.call}>
                {media.remote.map(({leg, account, stream}) => {
                    const peer = call.peers.find(p => p.leg === leg && p.account === account && p.verified);
                    return peer && <Stream key={leg} account={account} stream={stream} picture={peer.video} sink={media.output} />;
                })}
                {media.self && media.camera && <Stream stream={media.self} account={user} self picture />}
            </div>}
        </section>
    );
};

export const CallBar = () => {
    const { calls } = useChat();
    if (!calls.length) return null;
    return (
        <div className="calls">
            {calls.map((call) => (
                <Call key={call.call} call={call} />
            ))}
        </div>
    );
};
