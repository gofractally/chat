// PSSZ vectors produced by chat-core/src/transport.rs. readLines opens the
// same bounded list of byte strings used for a small public room batch.
import vectors from "./transport.pssz?bytes";
import { readLines } from "../ui/src/rooms/wire";

const parts = readLines(vectors);
if (parts.length !== 10) throw Error("Wrong number of transport fixtures");
export const transport = {
    range: parts[0]!, hint: parts[1]!, frame: parts[2]!, batch: parts[3]!, receipt: parts[4]!,
    index: parts[5]!, image: parts[6]!, data: parts[7]!, channel: parts[8]!, kinds: parts[9]!,
};
