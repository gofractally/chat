import { suite } from "../spec";
import { transport } from "../transport";
import {
    joinBytes,
    encodeFrame,
    decodeFrame,
    encodeHint,
    decodeHint,
    range,
    readRange,
    packLines,
    readLines,
    Kind,
    PAGE,
    IMAGE_LIMIT,
} from "../../ui/src/rooms/wire";

const { describe, it, expect } = suite("lib/room-wire");
const id = Uint8Array.from({ length: 16 }, (_, i) => i + 1);
const tag = id.subarray(0, 8);
describe("Public room wire format", () => {
    it("matches the Rust PSSZ schema and fixtures, including bounded offsets", () => {
        const boundary = range(12345678, id, 258),
            hint = encodeHint(Kind.have, tag, id),
            frame = encodeFrame(Kind.missing, "test-room", id);
        expect(boundary).toEqual(transport.range);
        expect(hint).toEqual(transport.hint);
        expect(frame).toEqual(transport.frame);
        expect(packLines([Uint8Array.of(170, 187), Uint8Array.of(204)])).toEqual(transport.batch);
        expect(joinBytes(boundary, Uint8Array.of(1, ...id, ...id))).toEqual(transport.index);
        expect(joinBytes(id, Uint8Array.of(2))).toEqual(transport.image);
        expect(joinBytes(id, Uint8Array.of(1, 2))).toEqual(transport.data);
        expect(Uint8Array.from(Object.values(Kind))).toEqual(transport.kinds);
        expect(readRange(boundary).before_tick).toBe(258);
        expect(readRange(boundary).before_ms).toBe(12345678);
        expect(decodeHint(hint, tag)?.body.buffer).toBe(hint.buffer);
        expect(decodeFrame(frame)?.body.buffer).toBe(frame.buffer);
    });
    it("rejects malformed, oversized and misrouted frames", () => {
        const h = encodeHint(Kind.want, tag, id);
        expect(decodeHint(h, new Uint8Array(8))).toBe(undefined);
        expect(decodeHint(h.slice(1), tag)).toBe(undefined);
        expect(() => encodeFrame(Kind.block, "test-room", new Uint8Array(IMAGE_LIMIT + 17))).toThrow();
        const frame = encodeFrame(Kind.data, "test-room", new Uint8Array(18));
        frame[13] = 16;
        expect(decodeFrame(frame)).toBe(undefined);
        const boundary = range(0, id);
        boundary[27] = PAGE + 1;
        expect(() => readRange(boundary)).toThrow();
        expect(() => packLines(Array(PAGE + 1).fill(id))).toThrow();
        const batch = packLines([id, id]);
        expect(readLines(batch)[1]?.buffer).toBe(batch.buffer);
        batch[4] = 8;
        expect(() => readLines(batch)).toThrow();
    });
});
