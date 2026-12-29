// A separate Chat document for Home's permission sheet. No inbox, keys,
// private account data, or peer connections are needed for this decision.
import { clientPlugin, dock, onlyInHome } from "@psibase/common-lib";
import { showRoomRequest, type ApprovalMethods } from "./lib/room-approval";

if (!onlyInHome()) {
    const plugin = clientPlugin<ApprovalMethods, Record<string, never>>();
    showRoomRequest(document, plugin, dock, new URLSearchParams(location.search));
}
