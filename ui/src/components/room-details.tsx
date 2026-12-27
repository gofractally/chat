import { useState } from "react";
import { useChat } from "../hooks/use-chat";
import { type Room, why } from "../plugin";
import type { RoomController, RoomView } from "../rooms/controller";
import { Account } from "./account";
import { LineField } from "./fields";

type Details = { rooms: RoomController; room: Room; view: RoomView };

const Mute = ({ rooms, author, muted }: { rooms: RoomController; author: string; muted: boolean }) => {
    const [error, setError] = useState("");
    const [busy, setBusy] = useState(false);
    const change = async () => {
        setBusy(true);
        setError("");
        try {
            await rooms.mute(author, !muted);
        } catch (e) {
            setError(why(e));
        } finally {
            setBusy(false);
        }
    };
    return (
        <>
            <button className="btn" type="button" disabled={busy} data-testid={muted ? "unmute-author" : "mute-author"} onClick={() => void change()}>
                {muted ? "Unmute" : "Mute"} <Account name={author} />
            </button>
            {error && <span role="alert">{error}</span>}
        </>
    );
};

export const MuteAuthor = ({ rooms, author }: { rooms: RoomController; author: string }) => (
    <details className="room-author">
        <summary className="from" title="Author options"><Account name={author} /></summary>
        <p>Hide their posts and stop relaying them on this device.</p>
        <Mute rooms={rooms} author={author} muted={false} />
    </details>
);

const RoomPolicy = ({ rooms, room, view }: Details) => {
    const [images, setImages] = useState(view.images);
    const [slow, setSlow] = useState(String(view.slow));
    const [busy, setBusy] = useState(false);
    const [error, setError] = useState("");
    const valid = /^[0-9]{1,5}$/.test(slow) && Number(slow) <= 86400;
    const save = async () => {
        if (!valid || busy) return;
        setBusy(true);
        setError("");
        try {
            await rooms.policy(room.name, images, Number(slow));
        } catch (e) {
            setError(why(e));
        } finally {
            setBusy(false);
        }
    };
    return (
        <div className="room-policy">
            <button type="button" className="btn" role="switch" data-testid="toggle-room-images" aria-label="Allow images" aria-checked={images}
                disabled={busy} onClick={() => setImages(!images)}>Images {images ? "on" : "off"}</button>
            <label>Slow mode
                <LineField words="Seconds" data-testid="room-slow" maxLength={5} inputMode="numeric" disabled={busy} value={slow} onChange={e => setSlow(e.target.value)} />
            </label>
            <button type="button" className="btn primary" data-testid="room-save" disabled={busy || !valid || (images === view.images && Number(slow) === view.slow)}
                onClick={() => void save()}>Save</button>
            <span className={valid ? "muted" : "error"}>Each person waits 1–86,400 seconds between posts. Set 0 to turn off.</span>
            {error && <p role="alert" className="error">{error}</p>}
        </div>
    );
};

const Moderation = ({ room, rooms }: Details) => {
    const [target, setTarget] = useState("");
    const [notice, setNotice] = useState("");
    const [error, setError] = useState("");
    const [busy, setBusy] = useState(false);
    const account = target.trim().replace(/^@/, "");
    const moderate = async (banned: boolean) => {
        if (!account || busy) return;
        setError("");
        setNotice("");
        if (room.admins.includes(account) || room.creator === account) {
            setError("Administrators cannot be banned.");
            return;
        }
        setBusy(true);
        try {
            await rooms.ban(room.name, account, banned);
            setNotice(banned ? "Ban applied." : "Ban removed.");
            setTarget("");
        } catch (e) {
            setError(why(e));
        } finally {
            setBusy(false);
        }
    };
    return (
        <div className="room-admin">
            <LineField words="Participant" value={target} spellCheck={false} disabled={busy} data-testid="moderation-target" onChange={e => { setTarget(e.target.value); setNotice(""); setError(""); }} />
            <button className="btn danger" type="button" disabled={busy || !account} onClick={() => void moderate(true)}>Ban</button>
            <button className="btn" type="button" disabled={busy || !account} onClick={() => void moderate(false)}>Unban</button>
            {notice && <p role="status">{notice}</p>}
            {error && <p role="alert" className="error">{error}</p>}
        </div>
    );
};

export const RoomDetails = (props: Details) => {
    const { user } = useChat();
    const { rooms, room, view } = props;
    const [error, setError] = useState("");
    const kept = view.kept ?? rooms.kept(room.name);
    const toggle = () => {
        setError("");
        try {
            rooms.keep(room.name, !kept);
        } catch (e) {
            setError(why(e));
        }
    };
    return (
        <details className="room-details" data-testid="room-details">
            <summary>Room settings{kept && <span className="room-kept">Kept live</span>}</summary>
            {room.name !== "everyone" && room.description && <p dir="auto">{room.description}</p>}
            <p>Only members can exchange posts. Connected members can share room history.</p>
            <div className="room-keep">
                <button className="btn" type="button" role="switch" data-testid="room-keep" aria-checked={kept}
                    aria-describedby="room-keep-help" onClick={toggle}>
                    Keep live <span aria-hidden>{kept ? "On" : "Off"}</span>
                </button>
                <span id="room-keep-help">Relay only this room’s posts while you’re in other chats. This turns off when you leave the room or close Chat.</span>
            </div>
            {error && <p role="alert" className="error">{error}</p>}
            {!view.images && <p>Images are disabled in this room.</p>}
            {view.muted.length > 0 && (
                <div className="room-muted">
                    <strong>Muted on this device</strong>
                    {view.muted.map(author => <Mute key={author} rooms={rooms} author={author} muted />)}
                </div>
            )}
            {room.admins.includes(user) && (
                <>
                    <RoomPolicy key={view.images + "-" + view.slow} {...props} />
                    <Moderation {...props} />
                </>
            )}
        </details>
    );
};
