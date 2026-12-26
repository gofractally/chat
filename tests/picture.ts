// The room editor tests use tiny synthetic files. Exercise resizing policy
// against the original fit() separately in lib/group-picture.test.ts.
export { PICTURE_WORDS } from "../ui/src/lib/group-picture";
export async function shrink(file: File) {
    if (!file.type.startsWith("image/")) throw new Error("That file is not a picture this browser can read.");
    return { mime: "image/webp", bytes: new Uint8Array(await file.arrayBuffer()) };
}
