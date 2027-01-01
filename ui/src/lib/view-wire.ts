// @ts-ignore PSIO is supplied by the SDK.
import { PsszSchema } from "../../psio/pssz.js";
import { viewSchema } from "./view-schema";

export const viewWire = PsszSchema.decode(viewSchema);
