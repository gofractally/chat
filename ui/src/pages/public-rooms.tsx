import { useEffect, useRef, useState, useSyncExternalStore } from "react";
import { ArrowLeft, Check, LogOut, Plus, Search, X } from "../../vendor/icons.mjs";
import { Link, useNavigate, useParams } from "../../vendor/router.mjs";
import { Account } from "../components/account";
import { LineField } from "../components/fields";
import { RoomIcon } from "../components/room-icon";
import { RoomStream } from "../components/room-stream";
import { useChat } from "../hooks/use-chat";
import { type Room, why } from "../plugin";
import type { RoomController } from "../rooms/controller";

const network = "everyone";
const roomTitle = (room: Room) => room.name === network ? "Everyone" : room.title;
const members = (room: Room) => room.members.toLocaleString() + (room.members === 1 ? " member" : " members");
const bytes = (value: string) => new TextEncoder().encode(value).length;
const path = (name: string) => "/rooms/" + encodeURIComponent(name);
const valid = (name: string) => /^[a-z][a-z0-9-]{2,31}$/.test(name) && !name.endsWith("-") && !name.includes("--");

const Back = () => (
    <Link to="/rooms" className="icon-btn" aria-label="Back to public rooms" data-testid="room-back">
        <ArrowLeft aria-hidden />
    </Link>
);
const Unavailable = () => (
    <div className="nothing">
        <RoomIcon />
        <p>Public rooms are unavailable here. Open Chat in Home to connect.</p>
        <Link className="btn" to="/">Back to chats</Link>
    </div>
);

const RoomMark = ({ room }: { room: Room }) => (
    <span aria-hidden className="room-mark" data-tone={room.name === network ? "network" : Math.floor(room.accent / 60)}>
        {room.name === network ? <RoomIcon /> : Array.from(room.title.trim() || room.name)[0].toLocaleUpperCase()}
    </span>
);

const Membership = ({rooms, name}: {rooms: RoomController; name: string}) => {
    const unread = rooms.unread(name);
    const following = rooms.following(name);
    const kept = rooms.kept(name);
    return (
        <span className="room-membership">
            {unread > 0 && <span className="unread" data-testid="room-mentions"
                aria-label={`${unread} unread ${unread === 1 ? "mention" : "mentions"}`}>@ {unread.toLocaleString()}</span>}
            {following && <span className="room-joined" data-testid="room-following"><Check aria-hidden /> Following</span>}
            {kept && <span className="room-kept" data-testid="room-kept">Kept live</span>}
            {!following && !kept && <span className="room-joined"><Check aria-hidden /> Joined</span>}
        </span>
    );
};

const Directory = ({ rooms }: { rooms: RoomController }) => {
    useSyncExternalStore(rooms.subscribe, rooms.revision);
    const [filter, setFilter] = useState("");
    const [mine, setMine] = useState(false);
    const [prefix, setPrefix] = useState("");
    const [items, setItems] = useState<Room[]>([]);
    const [cursor, setCursor] = useState("");
    const [busy, setBusy] = useState(true);
    const [error, setError] = useState("");
    const request = useRef(0);
    const load = async (after?: string) => {
        const id = ++request.current;
        setBusy(true);
        setError("");
        if (!after) {
            setItems([]);
            setCursor("");
        }
        try {
            const page = await rooms.list(prefix, mine, after);
            if (id !== request.current) return;
            const next = page.edges.map(e => e.node).filter(r => r.name.startsWith(prefix) && (!mine || (r.joined && !r.banned)));
            if (!mine && !after && page.pageInfo.hasNextPage && network.startsWith(prefix) && !next.some(r => r.name === network)) {
                const pinned = await rooms.info(network).catch(() => null);
                if (id !== request.current) return;
                if (pinned) next.unshift(pinned);
            }
            setItems(previous => {
                const rows = new Map([...(after ? previous : []), ...next].map(r => [r.name, r]));
                const pinned = rows.get(network);
                rows.delete(network);
                return pinned ? [pinned, ...rows.values()] : [...rows.values()];
            });
            const last = page.pageInfo.endCursor || page.edges.at(-1)?.cursor;
            setCursor(page.pageInfo.hasNextPage && last && last !== after ? last : "");
        } catch (e) {
            if (id === request.current) setError(why(e));
        } finally {
            if (id === request.current) setBusy(false);
        }
    };
    useEffect(() => {
        void load();
        return () => { request.current++; };
    }, [rooms, prefix, mine]);
    const search = () => setPrefix(filter.trim().toLowerCase().replace(/^#/, ""));
    return (
        <div className="sheet room-directory" data-testid="room-directory">
            <div className="conv-head">
                <h1>Public rooms</h1>
                <Link to="/new-room" className="btn primary" data-testid="nav-new-room"><Plus aria-hidden /> New room</Link>
            </div>
            <div className="room-body">
                <div className="room-search" role="search">
                    <LineField words="Search by room handle" value={filter} spellCheck={false} maxLength={33} data-testid="room-search"
                        onChange={e => { setFilter(e.target.value); if (!e.target.value) setPrefix(""); }}
                        onKeyDown={e => { if (e.key === "Enter" && !e.nativeEvent.isComposing) search(); }} />
                    {filter && <button type="button" className="icon-btn" aria-label="Clear search" onClick={() => { setFilter(""); setPrefix(""); }}><X aria-hidden /></button>}
                    <button type="button" className="icon-btn" aria-label="Search rooms" data-testid="search-rooms" onClick={search}><Search aria-hidden /></button>
                </div>
                <div role="group" aria-label="Show rooms" className="room-filters">
                    <button type="button" aria-pressed={!mine} onClick={() => setMine(false)}>Discover</button>
                    <button type="button" aria-pressed={mine} data-testid="joined-rooms" onClick={() => setMine(true)}>Joined</button>
                </div>
                {prefix && <p className="muted small" role="status">Handles starting with #{prefix}</p>}
                <ul aria-label="Public rooms" className="room-list" aria-busy={busy}>
                    {items.map(room => (
                        <li key={room.name}>
                            <Link to={path(room.name)} className="room-row" data-testid={room.name === network ? "room-everyone" : "room-row"} data-room={room.name}>
                                <RoomMark room={room} />
                                <span className="room-row-copy">
                                    <strong dir="auto">{roomTitle(room)}</strong>
                                    <span className="muted">#{room.name} · {members(room)}</span>
                                    {room.name === network ? <span className="room-summary">Anyone on the network can join</span>
                                        : room.description && <span className="room-summary" dir="auto">{room.description}</span>}
                                </span>
                                {room.joined && !room.banned && <Membership rooms={rooms} name={room.name} />}
                            </Link>
                        </li>
                    ))}
                </ul>
                {busy && <p role="status" className="muted">Loading rooms…</p>}
                {!busy && !error && !items.length && <p className="muted" role="status">
                    {prefix ? "No rooms match that handle." : mine ? "Rooms you join will appear here." : "Start a new room to bring people together."}
                </p>}
                {error && <p role="alert" className="error">{error}</p>}
                {!busy && (error || cursor) && <button type="button" className="btn" onClick={() => void load(cursor || undefined)}>{error ? "Try again" : "More rooms"}</button>}
            </div>
        </div>
    );
};

export const RoomDirectory = () => {
    const { rtc } = useChat();
    return rtc.rooms ? <Directory rooms={rtc.rooms} /> : <Unavailable />;
};

export const CreateRoom = () => {
    const { rtc } = useChat();
    const navigate = useNavigate();
    const [title, setTitle] = useState("");
    const [name, setName] = useState("");
    const [about, setAbout] = useState("");
    const [error, setError] = useState("");
    const [busy, setBusy] = useState(false);
    const here = useRef(true);
    useEffect(() => { here.current = true; return () => { here.current = false; }; }, []);
    if (!rtc.rooms) return <Unavailable />;
    const issue = name === network ? "The network already uses #everyone."
        : name && !valid(name) ? "Use 3–32 lowercase letters, digits or hyphens. Start with a letter and avoid doubled or trailing hyphens."
        : bytes(title.trim()) > 64 ? "Shorten the title to 64 bytes."
        : bytes(about.trim()) > 160 ? "Shorten the description to 160 bytes." : "";
    const create = async () => {
        if (!rtc.rooms || !title.trim() || !name || busy || issue) return;
        setBusy(true);
        setError("");
        try {
            await rtc.rooms.create(name, title.trim(), about.trim());
            if (here.current) navigate(path(name), { replace: true });
        } catch (e) {
            setError(why(e));
            setBusy(false);
        }
    };
    return (
        <div className="sheet" data-testid="new-room">
            <div className="conv-head"><Back /><h1>New public room</h1></div>
            <div className="room-body room-form">
                <p>Anyone can find and join this room. Only members can exchange posts. You’ll be its first administrator.</p>
                <label>Title<LineField words="Room title" data-testid="room-title" value={title} disabled={busy} maxLength={64} onChange={e => setTitle(e.target.value)} /></label>
                <label>Handle<LineField words="Room handle" data-testid="room-handle" value={name} disabled={busy} spellCheck={false} maxLength={33}
                    onChange={e => setName(e.target.value.toLowerCase().replace(/^#/, ""))} />
                    <span className="muted small">People use this to find the room, for example #garden-club.</span>
                </label>
                <label>Description (optional)<LineField words="What will people discuss?" data-testid="room-about" value={about} disabled={busy} maxLength={160} onChange={e => setAbout(e.target.value)} /></label>
                <p className="muted">Room members can see your posts and connect to you directly.</p>
                {(issue || error) && <p role="alert" className="error">{issue || error}</p>}
                <button type="button" className="btn primary" data-testid="create-room" disabled={!name || !title.trim() || busy || !!issue} onClick={() => void create()}>{busy ? "Creating…" : "Create room"}</button>
            </div>
        </div>
    );
};

const PublicRoom = ({ name, rooms }: { name: string; rooms: RoomController }) => {
    const { user } = useChat();
    const [room, setRoom] = useState<Room | null>(null);
    const [error, setError] = useState("");
    const [busy, setBusy] = useState(true);
    const [leaving, setLeaving] = useState(false);
    const [follow, setFollow] = useState(false);
    const [followError, setFollowError] = useState("");
    const following = useSyncExternalStore(rooms.subscribe, () => rooms.following(name));
    useEffect(() => { if (following) setFollowError(""); }, [following]);
    const request = useRef(0);
    const everyone = name === network;
    const load = async (act?: () => Promise<void>) => {
        const id = ++request.current;
        setError("");
        setBusy(true);
        try {
            if (!valid(name)) throw Error("Check the room handle.");
            if (act) await act();
            if (id !== request.current) return;
            const info = await rooms.info(name);
            if (id !== request.current) return;
            setRoom(info);
            if (!info) throw Error("This public room could not be found.");
        } catch (e) {
            if (id === request.current) setError(why(e));
        } finally {
            if (id === request.current) setBusy(false);
        }
    };
    useEffect(() => {
        void load();
        return () => { request.current++; };
    }, [name, rooms]);
    const join = () => void load(async () => {
        await rooms.join(name);
        setFollow(false);
        if (follow) {
            // A declined background grant does not undo successful membership.
            try { await rooms.follow(name, true); }
            catch (e) { setFollowError("You joined the room without following. " + why(e)); }
        }
    });
    const leave = () => {
        setLeaving(false);
        void load(async () => {
            await rooms.leave(name);
            setFollowError("");
            setRoom(null);
            if (following) {
                try { await rooms.follow(name, false); }
                catch (e) { setError(why(e)); }
            }
        });
    };
    const joined = room && !room.banned && room.joined;
    return (
        <div className="conversation public-room" data-testid="public-room">
            <div className="conv-head">
                <Back />
                <div className="conv-who grow">
                    <h1 className="conv-title" dir="auto">{room ? roomTitle(room) : "Public room"}</h1>
                    {room && <span className="room-facts muted small">#{room.name} · {members(room)}</span>}
                </div>
                {joined && user !== room.creator && !leaving && (
                    <button type="button" className="btn" data-testid="leave-room" disabled={busy} onClick={() => setLeaving(true)}><LogOut aria-hidden /> Leave</button>
                )}
            </div>
            {leaving && (
                <div className="banner" role="group" aria-label="Confirm leaving this room">
                    <span>
                        {room?.admins.includes(user) ? "Leave and give up your administrator role?" : "Leave this public room?"}
                        {rooms.kept(name) && " Leaving turns off Keep live."}
                        {following && " You’ll stop following this room."}
                    </span>
                    <div className="room-leave-actions">
                        <button type="button" className="btn" onClick={() => setLeaving(false)}>Cancel</button>
                        <button type="button" className="btn danger" data-testid="confirm-leave" onClick={leave}>Leave room</button>
                    </div>
                </div>
            )}
            {busy && !room && <p className="muted pad" role="status">Opening room…</p>}
            {error && <div className="banner"><span role="alert" className="error">{error}</span>{!room && <button type="button" className="btn" onClick={() => void load()}>Try again</button>}</div>}
            {joined && followError && <div className="banner" role="status">{followError}</div>}
            {room && !joined && (
                <div className="room-body room-intro">
                    <RoomMark room={room} />
                    <h2 dir="auto">{roomTitle(room)}</h2>
                    {!everyone && room.description && <p dir="auto">{room.description}</p>}
                    {!everyone && <p className="muted">Created by <Account name={room.creator} /></p>}
                    {room.banned ? <p role="status">You’re banned from this room.</p> : (
                        <>
                            <p>Only members can exchange posts. Joining lets members connect to you directly and share room history.</p>
                            <button type="button" role="checkbox" className="room-follow-choice" data-testid="join-follow"
                                aria-checked={follow} disabled={busy} aria-describedby="join-follow-help" onClick={() => setFollow(!follow)}>
                                <span aria-hidden>{follow && <Check />}</span>
                                Follow in background
                            </button>
                            <p id="join-follow-help" className="muted small">
                                Receive @mentions while Home is open and you’re signed in.
                                You’ll need background access. Quitting Chat from Home stops background activity.
                            </p>
                            <button type="button" className="btn primary" disabled={busy} data-testid="join-room"
                                onClick={join}>
                                {busy ? "Joining…" : "Join room"}
                            </button>
                        </>
                    )}
                </div>
            )}
            {room && joined && <RoomStream rooms={rooms} room={room} />}
        </div>
    );
};

export const RoomPage = () => {
    const { rtc } = useChat();
    const { room } = useParams();
    return rtc.rooms && room ? <PublicRoom key={room} name={room} rooms={rtc.rooms} /> : <Unavailable />;
};
