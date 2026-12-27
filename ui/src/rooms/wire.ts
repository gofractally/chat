// PSSZ RoomFrame { channel: [u8;8], kind: u8, room: string<32>, body: bytes<262160> }.
// The channel prefix reserves a distinct space in the Chat live data stream.
export const IMAGE_LIMIT = 256 * 1024;
export const PAGE = 24;
export const LINE_LIMIT = 4096;
export const Kind = {
    hello: 1,
    welcome: 2,
    have: 3,
    want: 4,
    data: 5,
    range: 6,
    index: 7,
    request: 8,
    batch: 9,
    image: 10,
    block: 11,
    missing: 12,
    goodbye: 13,
    changed: 14,
    reference: 15,
    original: 16,
    unavailable: 17,
    tips: 18,
} as const;
const prefix = Uint8Array.of(17, 0, 0, 0, 82, 79, 79, 77, 0, 0, 0, 1);
const name = /^[a-z][a-z0-9]*(?:-[a-z0-9]+)*$/;
const view = (bytes: Uint8Array) => new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
const invalid = () => Error("Invalid public room frame");
export const isRoomFrame = (bytes: Uint8Array) => bytes.length >= 12 && prefix.every((b, i) => bytes[i] === b);
export function joinBytes(a: Uint8Array, b: Uint8Array) {
    const out = new Uint8Array(a.length + b.length);
    out.set(a);
    out.set(b, a.length);
    return out;
}
function fits(kind: number, len: number) {
    switch (kind) {
        case Kind.hello:
        case Kind.welcome:
        case Kind.goodbye:
        case Kind.changed:
            return len === 0;
        case Kind.have:
        case Kind.want:
        case Kind.reference:
        case Kind.unavailable:
        case Kind.missing:
            return len === 16;
        case Kind.image:
            return len === 17;
        case Kind.original:
        case Kind.data:
            return len > 16 && len <= 16 + LINE_LIMIT;
        case Kind.range:
            return len === 28;
        case Kind.index:
            return len >= 29 && len <= 29 + PAGE * 16 && (len - 29) % 16 === 0;
        case Kind.tips:
        case Kind.request:
            return len >= 16 && len % 16 === 0 && len <= PAGE * 16;
        case Kind.batch:
            return len >= 4 && len <= PAGE * (4 + LINE_LIMIT);
        case Kind.block:
            return len > 16 && len <= 16 + IMAGE_LIMIT;
        default:
            return false;
    }
}
export function encodeFrame(kind: number, room: string, body: Uint8Array): Uint8Array {
    if (room.length < 3 || room.length > 32 || !name.test(room) || !fits(kind, body.length)) throw invalid();
    const bytes = new Uint8Array(21 + room.length + body.length);
    bytes.set(prefix);
    bytes[12] = kind;
    view(bytes).setUint32(13, 17, true);
    view(bytes).setUint32(17, 17 + room.length, true);
    for (let i = 0; i < room.length; ++i) bytes[21 + i] = room.charCodeAt(i);
    bytes.set(body, 21 + room.length);
    return bytes;
}
export function decodeFrame(bytes: Uint8Array) {
    if (bytes.length < 24 || !isRoomFrame(bytes)) return;
    const v = view(bytes),
        kind = bytes[12]!,
        end = v.getUint32(17, true) + 4;
    if (v.getUint32(13, true) !== 17 || end < 24 || end > 53 || end > bytes.length || !fits(kind, bytes.length - end)) return;
    const room = String.fromCharCode(...bytes.subarray(21, end));
    if (!name.test(room)) return;
    return { kind, room, body: bytes.subarray(end) };
}

// PSSZ Range { before_ms: u64, before_tick: u16, before_id: [u8;16], limit: u8 }.
export function range(time: number, id: Uint8Array, tick = 0): Uint8Array {
    if (!Number.isSafeInteger(time) || time < 0 || !Number.isInteger(tick) || tick < 0 || tick > 65535 || id.length !== 16) throw invalid();
    const b = new Uint8Array(28);
    b[0] = 27;
    view(b).setBigUint64(1, BigInt(time), true);
    view(b).setUint16(9, tick, true);
    b.set(id, 11);
    b[27] = PAGE;
    return b;
}
export function readRange(b: Uint8Array) {
    if (b.length !== 28 || b[0] !== 27 || b[27] !== PAGE) throw invalid();
    const before_ms = Number(view(b).getBigUint64(1, true));
    if (!Number.isSafeInteger(before_ms)) throw invalid();
    return { before_ms, before_tick: view(b).getUint16(9, true), before_id: before_ms ? b.slice(11, 27) : new Uint8Array() };
}

// PSSZ bounded list of packed, independently signed room lines.
export function packLines(lines: Uint8Array[]) {
    if (!lines.length || lines.length > PAGE || lines.some((l) => !l.length || l.length > LINE_LIMIT)) throw invalid();
    let at = 4 * lines.length;
    const out = new Uint8Array(lines.reduce((n, l) => n + l.length, at)),
        v = view(out);
    lines.forEach((l, i) => {
        v.setUint32(4 * i, at, true);
        out.set(l, at);
        at += l.length;
    });
    return out;
}
export function readLines(bytes: Uint8Array) {
    if (bytes.length < 4) throw invalid();
    const v = view(bytes),
        head = v.getUint32(0, true);
    if (head === 0 || head > PAGE * 4 || head > bytes.length || head % 4) throw invalid();
    const lines: Uint8Array[] = [];
    for (let i = 0; i < head; i += 4) {
        const start = v.getUint32(i, true),
            end = i + 4 < head ? v.getUint32(i + 4, true) : bytes.length;
        if (end <= start || end > bytes.length || end - start > LINE_LIMIT) throw invalid();
        lines.push(bytes.subarray(start, end));
    }
    return lines;
}

// Fixed PSSZ Hint { protocol: [u8;4], kind: u8, room_tag: [u8;8], id: [u8;16] }.
// The tag only routes a hint. Authorization always uses the signed room and registry.
const mark = Uint8Array.of(29, 82, 79, 79, 77);
export function isHint(b: Uint8Array) {
    return b.length === 30 && mark.every((byte, i) => byte === b[i]) && (b[5] === Kind.have || b[5] === Kind.want);
}
export function encodeHint(kind: 3 | 4, tag: Uint8Array, id: Uint8Array) {
    if (tag.length !== 8 || id.length !== 16) throw invalid();
    const out = new Uint8Array(30);
    out.set(mark);
    out[5] = kind;
    out.set(tag, 6);
    out.set(id, 14);
    return out;
}
export function decodeHint(bytes: Uint8Array, tag: Uint8Array) {
    if (!isHint(bytes) || tag.length !== 8 || !tag.every((b, i) => bytes[i + 6] === b)) return;
    const id = bytes.subarray(14);
    return { kind: bytes[5]!, id, body: id };
}
